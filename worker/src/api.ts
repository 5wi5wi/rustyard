// What the REST endpoints and the MCP tools return. Both go through here, so
// they answer the same way.

import type { Registry, Snapshot } from "./data.ts";
import { categories, normalize, search } from "./search.ts";
import { OSES, type IncumbentRecord, type Os } from "./types.ts";

export const SCHEMA = 1;
export const MAX_QUERY = 200;
export const DEFAULT_LIMIT = 20;
export const MAX_LIMIT = 100;

/** A request the caller can fix; becomes a 400 or an MCP tool error. */
export class BadRequest extends Error {}

export function parseOs(os: string | null | undefined): Os | undefined {
  if (os == null || os === "") return undefined;
  if (!(OSES as readonly string[]).includes(os)) {
    throw new BadRequest(`os must be one of ${OSES.join(", ")}`);
  }
  return os as Os;
}

export function parseLimit(limit: string | number | null | undefined, fallback = DEFAULT_LIMIT): number {
  if (limit == null || limit === "") return fallback;
  const n = typeof limit === "number" ? limit : /^\d+$/.test(limit) ? Number(limit) : NaN;
  if (!Number.isInteger(n) || n < 1 || n > MAX_LIMIT) {
    throw new BadRequest(`limit must be a whole number from 1 to ${MAX_LIMIT}`);
  }
  return n;
}

export interface SearchParams {
  query: string;
  os?: Os;
  category?: string;
  limit: number;
}

/** Rejects text longer than MAX_QUERY characters. */
export function capped(value: string, what: string): string {
  if (value.length > MAX_QUERY * 2 || [...value].length > MAX_QUERY) {
    throw new BadRequest(`${what} is longer than ${MAX_QUERY} characters`);
  }
  return value;
}

export function searchApps(data: Snapshot, p: SearchParams) {
  capped(p.query, "the query");
  if (p.category !== undefined) capped(p.category, "the category");
  const category = p.category ? normalize(p.category) : undefined;
  const items = [];
  for (const hit of search(data.index, p.query, p.os)) {
    if (items.length >= p.limit) break;
    if (category !== undefined && normalize(hit.app.manifest.category ?? "") !== category) continue;
    const record = data.records.get(hit.app.manifest.id);
    // apps.json and index.json are refreshed apart; skip an app one of them lacks.
    if (!record) continue;
    items.push({ ...record, alternative_to: hit.replaces });
  }
  return { schema: SCHEMA, generated_at: data.index.generated_at, query: p.query, items };
}

/** `apps/<id>.json`, or undefined for an id the registry does not have. */
export async function getApp(registry: Registry, data: Snapshot, id: string, waitUntil?: (p: Promise<unknown>) => void) {
  if (!data.records.has(id)) return undefined;
  return registry.detail(id, waitUntil);
}

/** The program and its alternatives, by its id, name or one of its aliases. */
export function findAlternatives(data: Snapshot, program: string): IncumbentRecord | undefined {
  const n = normalize(capped(program, "the program name"));
  if (n === "") return undefined;
  return data.incumbents.items.find(
    (i) => normalize(i.id) === n || normalize(i.name) === n || i.aliases.some((a) => normalize(a) === n),
  );
}

export function listCategories(data: Snapshot) {
  return { schema: SCHEMA, generated_at: data.index.generated_at, items: categories(data.index) };
}
