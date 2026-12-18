// The app's search, for the front page: a port of crates/core/src/search.rs.
// `scripts/site-parity.mjs` checks that it ranks exactly like
// `rustyard search`; the Site search workflow fails on any difference.
//
// It reads the same shape as registry/index.json, cut down to the fields
// search uses (see `search_data` in rustyard-site.rs). Rust semantics kept:
// `is_alphanumeric` is Unicode Alphabetic or a number, `to_lowercase` per
// code point, `str::len` in UTF-8 bytes, `split_whitespace` on White_Space and
// `String::cmp` in code point order.
"use strict";

(() => {
  const ALNUM = /[\p{Alphabetic}\p{N}]/u;
  const NOT_ALNUM = /[^\p{Alphabetic}\p{N}]/u;
  const WHITESPACE = /\p{White_Space}+/u;

  const normalize = (s) => {
    let out = "";
    for (const c of s) if (ALNUM.test(c)) out += c.toLowerCase();
    return out;
  };

  const remembered = new Map();
  const norm = (s) => {
    let n = remembered.get(s);
    if (n === undefined) {
      n = normalize(s);
      remembered.set(s, n);
    }
    return n;
  };

  const byteLen = (s) => {
    let n = 0;
    for (const c of s) {
      const p = c.codePointAt(0);
      n += p < 0x80 ? 1 : p < 0x800 ? 2 : p < 0x10000 ? 3 : 4;
    }
    return n;
  };

  const cmpStr = (a, b) => {
    const x = [...a];
    const y = [...b];
    for (let i = 0; i < Math.min(x.length, y.length); i++) {
      const d = x[i].codePointAt(0) - y[i].codePointAt(0);
      if (d !== 0) return d < 0 ? -1 : 1;
    }
    return x.length === y.length ? 0 : x.length < y.length ? -1 : 1;
  };

  const altName = (alt) => (typeof alt === "string" ? alt : alt.name);
  const altRelation = (alt) => (typeof alt === "string" ? "direct" : (alt.relation ?? "direct"));
  const matches = (inc, n) =>
    n !== "" && (norm(inc.id) === n || norm(inc.name) === n || (inc.aliases ?? []).some((a) => norm(a) === n));
  const description = (app) => app.manifest.description ?? app.meta?.description ?? "";
  const unofficial = (app) => app.meta?.unofficial ?? app.manifest.unofficial ?? undefined;
  const partialRust = (app) => app.meta?.partial_rust ?? false;
  const stars = (app) => app.meta?.stars ?? 0;
  const supports = (app, os) => (app.meta?.platforms ?? []).includes(os);

  const lookups = new WeakMap();
  const incumbent = (index, name) => {
    let seen = lookups.get(index);
    if (!seen) lookups.set(index, (seen = new Map()));
    if (!seen.has(name)) {
      const n = normalize(name);
      seen.set(
        name,
        (index.incumbents ?? []).find((i) => matches(i, n)),
      );
    }
    return seen.get(name);
  };
  const incumbentName = (index, alt) => incumbent(index, alt)?.name ?? alt;

  const descWords = new WeakMap();
  const descriptionWords = (app) => {
    let words = descWords.get(app);
    if (!words) {
      words = new Set(description(app).toLowerCase().split(NOT_ALNUM).map(normalize));
      descWords.set(app, words);
    }
    return words;
  };

  /** Apps for `query`, best first: [{ app, score, replaces: { name, relation } | null }]. */
  const search = (index, query, os) => {
    const q = normalize(query);
    const words = query
      .split(WHITESPACE)
      .filter((w) => w !== "")
      .map(normalize)
      .filter((w) => byteLen(w) >= 2);
    const qLong = byteLen(q) >= 3;
    const hits = [];
    for (const app of index.apps) {
      const alts = app.manifest.alternatives_to ?? [];
      let score = 0;
      let replaces = null;
      if (q === "") {
        score = 1;
      } else {
        for (const alt of alts) {
          const inc = incumbent(index, altName(alt));
          const exact = (inc !== undefined && matches(inc, q)) || norm(altName(alt)) === q;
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
        if (name === q || id === q || isBinary) nameScore = 900;
        else if (name.startsWith(q) || id.startsWith(q)) nameScore = 700;
        else if (qLong && (name.includes(q) || id.includes(q))) nameScore = 500;
        if (nameScore > score) {
          score = nameScore;
          replaces = null;
        }
        if (score === 0 && words.length > 1) {
          // "replace grep", "alternative to vscode"
          for (const alt of alts) {
            const inc = incumbent(index, altName(alt));
            if (words.some((w) => (inc !== undefined && matches(inc, w)) || norm(altName(alt)) === w)) {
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
  };

  globalThis.RustyardSearch = { search, normalize };
})();
