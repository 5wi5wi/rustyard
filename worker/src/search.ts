// A port of `crates/core/src/search.rs` and the helpers it uses from
// `crates/core/src/registry.rs`. Keep the two in step: `scripts/parity.mjs`
// compares this with `rustyard search --json` and CI fails on any difference.
//
// Rust semantics kept on purpose:
// - `char::is_alphanumeric` is Unicode Alphabetic or a number (Nd, Nl, No):
//   `[\p{Alphabetic}\p{N}]`.
// - `char::to_lowercase` maps one character at a time, so `normalize` lowercases
//   per code point (no final-sigma rule). `str::to_lowercase` on descriptions
//   does apply it, as `String.prototype.toLowerCase` does.
// - `str::len` counts UTF-8 bytes, not characters.
// - `split_whitespace` splits on Unicode White_Space.
// - `String::cmp` compares bytes, which is code point order, not UTF-16 order.

import type { Alternative, App, Incumbent, Index, Os, Relation } from "./types.ts";

const ALNUM = /[\p{Alphabetic}\p{N}]/u;
const NOT_ALNUM = /[^\p{Alphabetic}\p{N}]/u;
const WHITESPACE = /\p{White_Space}+/u;
const utf8 = new TextEncoder();

/** Lowercase alphanumerics only: "VS Code" and "vscode" compare equal. */
export function normalize(s: string): string {
  let out = "";
  for (const c of s) {
    if (ALNUM.test(c)) out += c.toLowerCase();
  }
  return out;
}

/**
 * `normalize` for registry text, remembered: search compares the same names
 * thousands of times per query. Callers' input goes through `normalize`, so
 * the cache holds only registry strings; it is emptied if it ever grows past
 * what a registry could fill.
 */
const remembered = new Map<string, string>();
function norm(s: string): string {
  let n = remembered.get(s);
  if (n === undefined) {
    if (remembered.size > 50_000) remembered.clear();
    n = normalize(s);
    remembered.set(s, n);
  }
  return n;
}

/** Length in UTF-8 bytes, like Rust's `str::len`. */
function byteLen(s: string): number {
  return utf8.encode(s).length;
}

/** Rust's `str::cmp`: by code point. */
export function cmpStr(a: string, b: string): number {
  const x = [...a];
  const y = [...b];
  const n = Math.min(x.length, y.length);
  for (let i = 0; i < n; i++) {
    const d = x[i]!.codePointAt(0)! - y[i]!.codePointAt(0)!;
    if (d !== 0) return d < 0 ? -1 : 1;
  }
  return x.length === y.length ? 0 : x.length < y.length ? -1 : 1;
}

export function altName(alt: Alternative): string {
  return typeof alt === "string" ? alt : alt.name;
}

export function altRelation(alt: Alternative): Relation {
  return typeof alt === "string" ? "direct" : (alt.relation ?? "direct");
}

export function incumbentMatches(inc: Incumbent, name: string): boolean {
  return matchesNormalized(inc, normalize(name));
}

/** `incumbentMatches` for a name that is already normalized. */
function matchesNormalized(inc: Incumbent, n: string): boolean {
  return n !== "" && (norm(inc.id) === n || norm(inc.name) === n || (inc.aliases ?? []).some((a) => norm(a) === n));
}

/** Incumbent lookups by `alternatives_to` name, per index. */
const lookups = new WeakMap<Index, Map<string, Incumbent | undefined>>();

export function findIncumbent(index: Index, name: string): Incumbent | undefined {
  let seen = lookups.get(index);
  if (!seen) {
    seen = new Map();
    lookups.set(index, seen);
  }
  if (seen.has(name)) return seen.get(name);
  const n = normalize(name);
  const found = (index.incumbents ?? []).find((i) => matchesNormalized(i, n));
  // Only registry names are remembered; a caller's name is looked up fresh.
  if (seen.size < 10_000) seen.set(name, found);
  return found;
}

/** The normalized words of an app's description, per app. */
const descWords = new WeakMap<App, Set<string>>();
function descriptionWords(app: App): Set<string> {
  let words = descWords.get(app);
  if (!words) {
    words = new Set(description(app).toLowerCase().split(NOT_ALNUM).map(normalize));
    descWords.set(app, words);
  }
  return words;
}

/** Display name of what an `alternatives_to` entry refers to. */
export function incumbentName(index: Index, alt: string): string {
  return findIncumbent(index, alt)?.name ?? alt;
}

export function description(app: App): string {
  return app.manifest.description ?? app.meta?.description ?? "";
}

export function unofficial(app: App): string | undefined {
  return app.meta?.unofficial ?? app.manifest.unofficial ?? undefined;
}

export function partialRust(app: App): boolean {
  return app.meta?.partial_rust ?? false;
}

function stars(app: App): number {
  return app.meta?.stars ?? 0;
}

function supports(app: App, os: Os): boolean {
  return (app.meta?.platforms ?? []).includes(os);
}

export interface Hit {
  app: App;
  score: number;
  /** Set when the hit is an alternative to what was searched for. */
  replaces: { name: string; relation: Relation } | null;
}

export function search(index: Index, query: string, os?: Os): Hit[] {
  const q = normalize(query);
  const words = query
    .split(WHITESPACE)
    .filter((w) => w !== "")
    .map(normalize)
    .filter((w) => byteLen(w) >= 2);
  const qLong = byteLen(q) >= 3;
  const hits: Hit[] = [];
  for (const app of index.apps) {
    const alts = app.manifest.alternatives_to ?? [];
    let score = 0;
    let replaces: Hit["replaces"] = null;
    if (q === "") {
      score = 1;
    } else {
      for (const alt of alts) {
        const inc = findIncumbent(index, altName(alt));
        const exact = (inc !== undefined && matchesNormalized(inc, q)) || norm(altName(alt)) === q;
        const prefix =
          qLong && (norm(altName(alt)).startsWith(q) || (inc !== undefined && norm(inc.name).startsWith(q)));
        if (exact || prefix) {
          const s = (exact ? 1000 : 600) + (altRelation(alt) === "direct" ? 50 : 0);
          if (s > score) {
            score = s;
            replaces = { name: incumbentName(index, altName(alt)), relation: altRelation(alt) };
          }
        }
      }
      const name = norm(app.manifest.name);
      const id = norm(app.manifest.id);
      const isBinary = (app.manifest.binaries ?? []).some((b) => norm(b) === q);
      let nameScore = 0;
      if (name === q || id === q || isBinary) {
        nameScore = 900;
      } else if (name.startsWith(q) || id.startsWith(q)) {
        nameScore = 700;
      } else if (qLong && (name.includes(q) || id.includes(q))) {
        nameScore = 500;
      }
      if (nameScore > score) {
        score = nameScore;
        replaces = null;
      }
      if (score === 0 && words.length > 1) {
        // "replace grep", "alternative to vscode"
        for (const alt of alts) {
          const inc = findIncumbent(index, altName(alt));
          if (words.some((w) => (inc !== undefined && matchesNormalized(inc, w)) || norm(altName(alt)) === w)) {
            score = 800 + (altRelation(alt) === "direct" ? 50 : 0);
            replaces = { name: incumbentName(index, altName(alt)), relation: altRelation(alt) };
          }
        }
      }
      if (score === 0) {
        const desc = descriptionWords(app);
        const cat = app.manifest.category != null ? norm(app.manifest.category) : "";
        for (const w of words) {
          if (cat === w) score += 150;
          if (w === "unofficial" && unofficial(app) !== undefined) score += 150;
          if ((w === "partial" || w === "partly") && partialRust(app)) score += 150;
          if (desc.has(w)) score += 100;
        }
      }
    }
    if (score === 0) continue;
    if (os !== undefined && supports(app, os)) score += 20;
    hits.push({ app, score, replaces });
  }
  hits.sort(
    (a, b) =>
      b.score - a.score ||
      Number(partialRust(a.app)) - Number(partialRust(b.app)) ||
      stars(b.app) - stars(a.app) ||
      cmpStr(a.app.manifest.name, b.app.manifest.name),
  );
  return hits;
}

/** Categories with the number of apps in each, by id (`api::categories`). */
export function categories(index: Index): { id: string; apps: number }[] {
  const counts = new Map<string, number>();
  for (const app of index.apps) {
    const c = app.manifest.category;
    if (c != null) counts.set(c, (counts.get(c) ?? 0) + 1);
  }
  return [...counts.entries()].sort((a, b) => cmpStr(a[0], b[0])).map(([id, apps]) => ({ id, apps }));
}
