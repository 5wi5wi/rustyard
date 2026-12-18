// Registry data, fetched from the static files on rustyard.store and kept in
// module memory. Each file is revalidated with If-None-Match at most every
// REFRESH_MS. When a fetch fails, the last good copy stays in use.

import { readCapped } from "./body.ts";
import type { AppRecord, IncumbentRecord, Index, List } from "./types.ts";

export const REFRESH_MS = 10 * 60 * 1000;
/** After a failed fetch, wait this long before trying again. */
const RETRY_MS = 60 * 1000;
/** The index is under 1 MB; anything far larger is not the registry. */
const MAX_BYTES = 16 * 1024 * 1024;
/** GitHub Pages answers in well under a second. */
const TIMEOUT_MS = 10 * 1000;

export class DataUnavailable extends Error {}

interface Entry<T> {
  value?: T;
  etag?: string;
  checkedAt: number;
  pending?: Promise<void>;
}

/** One JSON file at a URL, cached with its ETag. */
class Resource<T> {
  private entry: Entry<T> = { checkedAt: 0 };
  private readonly url: string;
  private readonly parse: (body: unknown, previous: T | undefined) => T;

  constructor(url: string, parse: (body: unknown, previous: T | undefined) => T) {
    this.url = url;
    this.parse = parse;
  }

  /**
   * The current value. Waits for the first fetch; afterwards a stale value is
   * returned at once and refreshed in the background through `waitUntil`.
   * `undefined` when the file does not exist (404) and never did.
   */
  async get(waitUntil?: (p: Promise<unknown>) => void): Promise<T | undefined> {
    const e = this.entry;
    const now = Date.now();
    const due = now - e.checkedAt >= (e.value === undefined && e.checkedAt > 0 ? RETRY_MS : REFRESH_MS);
    if (due && !e.pending) {
      e.pending = this.refresh().finally(() => {
        e.pending = undefined;
      });
    }
    if (e.pending) {
      // Let the fetch finish even if this request ends first.
      waitUntil?.(e.pending);
      if (e.value === undefined) await e.pending;
    }
    return e.value;
  }

  private async refresh(): Promise<void> {
    const e = this.entry;
    try {
      const headers: Record<string, string> = { accept: "application/json" };
      if (e.etag && e.value !== undefined) headers["if-none-match"] = e.etag;
      const res = await fetch(this.url, { headers, signal: AbortSignal.timeout(TIMEOUT_MS) });
      if (res.status === 304 && e.value !== undefined) {
        e.checkedAt = Date.now();
        return;
      }
      // A file that never existed is absent. One that disappears is more
      // likely a broken deploy or an outage: keep the copy we have.
      if (res.status === 404 && e.value === undefined) {
        await res.body?.cancel();
        e.etag = undefined;
        e.checkedAt = Date.now();
        return;
      }
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const text = await readCapped(res, MAX_BYTES);
      if (text === undefined) throw new Error(`larger than ${MAX_BYTES} bytes`);
      const value = this.parse(JSON.parse(text), e.value);
      e.value = value;
      e.etag = res.headers.get("etag") ?? undefined;
      e.checkedAt = Date.now();
    } catch (err) {
      // Keep the last good copy. Log the file, never a caller's query.
      console.error(`registry data: fetching ${this.url} failed: ${err instanceof Error ? err.message : err}`);
      // Try again after RETRY_MS (see `get`).
      e.checkedAt = e.value === undefined ? Date.now() : Date.now() - REFRESH_MS + RETRY_MS;
    }
  }
}

const isString = (v: unknown): v is string => typeof v === "string";
const isStrings = (v: unknown) => v === undefined || (Array.isArray(v) && v.every(isString));
const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const optString = (v: unknown) => v === undefined || v === null || isString(v);

/**
 * Checks every field search reads, so one bad record makes the whole file
 * fail (and the last good copy stay) instead of breaking searches later.
 * A file that lost more than half of its entries is refused too: a registry
 * does not shrink like that, a broken build does.
 */
function checkShrink(name: string, count: number, previous: number | undefined) {
  if (previous !== undefined && count < previous / 2) {
    throw new Error(`${name} went from ${previous} to ${count} entries`);
  }
}

function validAlternative(a: unknown): boolean {
  return isString(a) || (isObject(a) && isString(a.name) && (a.relation === undefined || a.relation === "direct" || a.relation === "partial"));
}

function validApp(a: unknown): boolean {
  if (!isObject(a) || !isObject(a.manifest)) return false;
  const m = a.manifest;
  const meta = a.meta;
  return (
    isString(m.id) &&
    isString(m.name) &&
    optString(m.description) &&
    optString(m.category) &&
    optString(m.unofficial) &&
    isStrings(m.binaries) &&
    (m.alternatives_to === undefined || (Array.isArray(m.alternatives_to) && m.alternatives_to.every(validAlternative))) &&
    (meta === undefined ||
      (isObject(meta) &&
        optString(meta.description) &&
        optString(meta.unofficial) &&
        (meta.stars === undefined || typeof meta.stars === "number") &&
        (meta.partial_rust === undefined || typeof meta.partial_rust === "boolean") &&
        isStrings(meta.platforms)))
  );
}

function validIncumbent(i: unknown): boolean {
  return isObject(i) && isString(i.id) && isString(i.name) && isStrings(i.aliases);
}

function parseIndex(body: unknown, previous: Index | undefined): Index {
  if (!isObject(body) || body.schema !== 1 || !isString(body.generated_at) || !Array.isArray(body.apps)) {
    throw new Error("unsupported registry index");
  }
  if (!body.apps.every(validApp)) throw new Error("registry index has an invalid app");
  if (body.incumbents !== undefined && !(Array.isArray(body.incumbents) && body.incumbents.every(validIncumbent))) {
    throw new Error("registry index has an invalid incumbent");
  }
  const index = body as unknown as Index;
  checkShrink("index.json", index.apps.length, previous?.apps.length);
  return index;
}

function parseList<T>(body: unknown, valid: (item: unknown) => boolean, previous: List<T> | undefined): List<T> {
  if (!isObject(body) || body.schema !== 1 || !Array.isArray(body.items)) throw new Error("unsupported list");
  if (!body.items.every(valid)) throw new Error("list has an invalid entry");
  const list = body as unknown as List<T>;
  checkShrink("list", list.items.length, previous?.items.length);
  return list;
}

const validRecord = (a: unknown) => isObject(a) && isString(a.id) && optString(a.category);

export interface Snapshot {
  index: Index;
  apps: List<AppRecord>;
  /** Records from apps.json by id. */
  records: Map<string, AppRecord>;
  incumbents: List<IncumbentRecord>;
}

/** Everything one base URL serves. */
export class Registry {
  private readonly index: Resource<Index>;
  private readonly apps: Resource<{ list: List<AppRecord>; byId: Map<string, AppRecord> }>;
  private readonly incumbents: Resource<List<IncumbentRecord>>;
  private readonly details = new Map<string, Resource<Record<string, unknown>>>();

  private readonly base: string;

  constructor(base: string) {
    this.base = base;
    this.index = new Resource(`${base}/index.json`, parseIndex);
    this.apps = new Resource(`${base}/apps.json`, (b, prev) => {
      const list = parseList<AppRecord>(b, validRecord, prev?.list);
      return { list, byId: new Map(list.items.map((a) => [a.id, a])) };
    });
    this.incumbents = new Resource(`${base}/incumbents.json`, (b, prev) =>
      parseList<IncumbentRecord>(b, validIncumbent, prev),
    );
  }

  async snapshot(waitUntil?: (p: Promise<unknown>) => void): Promise<Snapshot> {
    const [index, apps, incumbents] = await Promise.all([
      this.index.get(waitUntil),
      this.apps.get(waitUntil),
      this.incumbents.get(waitUntil),
    ]);
    if (!index || !apps || !incumbents) throw new DataUnavailable("registry data is not available right now");
    return { index, apps: apps.list, records: apps.byId, incumbents };
  }

  /** `apps/<id>.json`, for an id known to be in the registry. */
  async detail(id: string, waitUntil?: (p: Promise<unknown>) => void): Promise<Record<string, unknown> | undefined> {
    let r = this.details.get(id);
    if (!r) {
      r = new Resource(`${this.base}/apps/${encodeURIComponent(id)}.json`, (b) => {
        if (!isObject(b) || b.id !== id) throw new Error("not the app's record");
        return b;
      });
      this.details.set(id, r);
    }
    return r.get(waitUntil);
  }
}

const registries = new Map<string, Registry>();

export function registry(base: string): Registry {
  const key = base.replace(/\/+$/, "");
  let r = registries.get(key);
  if (!r) {
    r = new Registry(key);
    registries.set(key, r);
  }
  return r;
}
