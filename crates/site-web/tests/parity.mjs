// Checks that the website's search ranks exactly like `rustyard search`: the
// front page's WebAssembly build of crates/site-web, run on the index and on
// the data the built front page carries, against the CLI. That catches front
// page data that leaves out something search reads, and a build that differs.
//
//   node crates/site-web/tests/parity.mjs <rustyard binary> <built site dir> <site-web package dir> [<index.json>]
//
// The package dir is what `cargo xtask site-web` wrote: rustyard-site serves
// the same module, with a call that starts it in a browser added to its loader.
// The site must be built from the same index.
//
// The index is registry/index.json unless given. RUSTYARD_HOME points at a
// directory of its own: empty for registry/index.json, which the CLI carries,
// else with the given index as its cached index, which the CLI reads only when
// it is not older than the one it carries. Give an index with features and
// claims to compare how feature words rank.
// The CLI ranks apps for the system it runs on higher, so the website's search
// gets the same system.

import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { isDeepStrictEqual } from "node:util";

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
  "zelij",
  "ripgerp",
  "elastisearch",
  "postmn",
  "termnal",
  "terminal file manager",
  "gpu terminal ligatures",
  "terminal with GPU-rendering, ligatures and splits",
  "editor without telemetry",
  "an alternative to grep with a gui",
  "terminal with gpu rendering and splits",
  "editor with vi mode",
  "notes app no telemetry",
  "self hosted search engine",
  "terminal without gpu",
  "sixel",
  "vi mode",
  "s3 compatible storage",
  "Vim-Keybindings",
  "editor not ai",
];

const [bin, site, web, given] = process.argv.slice(2);
if (!bin || !site || !web) {
  console.error(
    "usage: node crates/site-web/tests/parity.mjs <rustyard binary> <built site dir> <site-web package dir> [<index.json>]",
  );
  process.exit(2);
}

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
const carried = join(repo, "registry/index.json");
const indexFile = given ? resolve(given) : carried;
const indexText = readFileSync(indexFile, "utf8");
const index = JSON.parse(indexText);
if (given && index.generated_at < JSON.parse(readFileSync(carried, "utf8")).generated_at) {
  throw new Error(`${given} is older than registry/index.json, so rustyard would not read it`);
}
const os = { darwin: "macos", linux: "linux", win32: "windows" }[process.platform];
if (!os) throw new Error(`unsupported platform ${process.platform}`);

const glue = await import(pathToFileURL(join(web, "home.js")));
glue.initSync({ module: readFileSync(join(web, "home_bg.wasm")) });

const home = readFileSync(join(site, "index.html"), "utf8");
const embedded = home.match(/<script type="application\/json" id="search-data">(.*?)<\/script>/s);
if (!embedded || !/<script type="module" src="\/home\.js\?v=\w+"><\/script>/.test(home)) {
  throw new Error(`${site}/index.html has no search data, or does not load the search`);
}
if (JSON.parse(embedded[1]).generated_at !== index.generated_at) {
  throw new Error(`${site} was built from another index than ${indexFile}`);
}
const runs = [
  ["whole index", new glue.Search(indexText)],
  ["front page data", new glue.Search(embedded[1])],
];

const cliHome = mkdtempSync(join(process.env.RUNNER_TEMP ?? tmpdir(), "rustyard-parity-"));
if (given) {
  mkdirSync(join(cliHome, "cache"));
  writeFileSync(join(cliHome, "cache/index.json"), indexText);
}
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
    for (const [name, search] of runs) {
      const got = JSON.parse(search.run(q, os)).map((h) => [h.id, h.replaces]);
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

const features = index.features?.length ?? 0;
console.log(
  `${QUERIES.length - failed} of ${QUERIES.length} queries match (os=${os}, ${index.apps.length} apps, ${features} features)`,
);
process.exit(failed ? 1 : 0);
