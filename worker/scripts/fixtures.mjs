// Writes the static API files for the repository's registry/index.json to
// test/fixtures/, with the same program that builds rustyard.store
// (`rustyard-site`). The tests serve them in place of https://rustyard.store/api/v1.
// Needs a Rust toolchain.
//
//   node scripts/fixtures.mjs           always rebuild
//   node scripts/fixtures.mjs --stale   only when registry/index.json changed

import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const worker = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const repo = resolve(worker, "..");
const fixtures = join(worker, "test/fixtures");
const index = join(repo, "registry/index.json");

if (
  process.argv.includes("--stale") &&
  existsSync(join(fixtures, "apps.json")) &&
  existsSync(join(fixtures, "index.json")) &&
  readFileSync(join(fixtures, "index.json")).equals(readFileSync(index))
) {
  process.exit(0);
}

const out = mkdtempSync(join(process.env.RUNNER_TEMP ?? tmpdir(), "rustyard-site-"));
try {
  execFileSync(
    "cargo",
    ["run", "-q", "-p", "rustyard-core", "--bin", "rustyard-site", "--", index, out],
    { cwd: repo, stdio: ["ignore", "ignore", "inherit"] },
  );
  rmSync(fixtures, { recursive: true, force: true });
  cpSync(join(out, "api/v1"), fixtures, { recursive: true });
  console.log(`wrote ${fixtures}`);
} finally {
  rmSync(out, { recursive: true, force: true });
}
