// Checks that the website's search (site/search.js) ranks exactly like
// `rustyard search`.
//
//   node scripts/site-parity.mjs <rustyard binary> <built site dir>
//
// It runs site/search.js on registry/index.json, which the CLI has compiled
// in, and on the cut-down data the built front page carries. RUSTYARD_HOME
// points at an empty directory so the CLI uses no cached index. The CLI ranks
// apps for the system it runs on higher, so the website's search gets the
// same system.

import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { isDeepStrictEqual } from "node:util";
import { runInNewContext } from "node:vm";

const QUERIES = [
  "vscode",
  "VS Code",
  "Visual Studio Code",
  "grep",
  "ls",
  "cat",
  "find",
  "tmux",
  "bash",
  "git",
  "Elasticsearch",
  "postman",
  "photoshop",
  "replace grep",
  "alternative to vscode",
  "rg",
  "terminal",
  "unofficial",
  "partly",
  "editor",
  "zed",
  "ripgrep",
  "sea",
  "",
  "x",
  "file manager",
  "fast terminal emulator",
  "PARTIAL rust",
  "  grep  ",
  "Ærlig søk ΟΔΟΣ",
];

const [bin, site] = process.argv.slice(2);
if (!bin || !site) {
  console.error("usage: node scripts/site-parity.mjs <rustyard binary> <built site dir>");
  process.exit(2);
}

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const os = { darwin: "macos", linux: "linux", win32: "windows" }[process.platform];
if (!os) throw new Error(`unsupported platform ${process.platform}`);

// site/search.js is a browser script: run it and take what it defines.
const sandbox = {};
runInNewContext(readFileSync(join(repo, "site/search.js"), "utf8"), sandbox);
const { search } = sandbox.RustyardSearch;

const home = readFileSync(join(site, "index.html"), "utf8");
const embedded = home.match(/<script type="application\/json" id="search-data">(.*?)<\/script>/s);
if (!embedded) throw new Error(`${site}/index.html has no search data`);
const runs = [
  ["whole index", JSON.parse(readFileSync(join(repo, "registry/index.json"), "utf8"))],
  ["front page data", JSON.parse(embedded[1])],
];

const cliHome = mkdtempSync(join(process.env.RUNNER_TEMP ?? tmpdir(), "rustyard-parity-"));
let failed = 0;
try {
  for (const q of QUERIES) {
    const out = execFileSync(bin, ["search", "--json", q], {
      env: { ...process.env, RUSTYARD_HOME: cliHome },
      encoding: "utf8",
      maxBuffer: 64 * 1024 * 1024,
    });
    const want = JSON.parse(out).items.map((i) => [i.id, i.alternative_to]);
    let ok = true;
    for (const [name, data] of runs) {
      // Array.from and the spread make plain objects of this realm, which
      // isDeepStrictEqual compares with the CLI's.
      const got = Array.from(search(data, q, os), (h) => [h.app.manifest.id, h.replaces && { ...h.replaces }]);
      if (!isDeepStrictEqual(want, got)) {
        ok = false;
        const i = want.findIndex((w, n) => !isDeepStrictEqual(w, got[n]));
        console.error(
          `FAIL ${JSON.stringify(q)} (${name}): first difference at #${i + 1}\n  rustyard: ${JSON.stringify(want.slice(i, i + 3))}\n  website:  ${JSON.stringify(got.slice(i, i + 3))}\n  (${want.length} vs ${got.length} results)`,
        );
      }
    }
    if (ok) console.log(`ok   ${JSON.stringify(q)}: ${want.length} results${want.length ? `, first ${want[0][0]}` : ""}`);
    else failed++;
  }
} finally {
  rmSync(cliHome, { recursive: true, force: true });
}

console.log(`${QUERIES.length - failed} of ${QUERIES.length} queries match (os=${os})`);
process.exit(failed ? 1 : 0);
