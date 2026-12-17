# Plan: kill switch, release cooldown and upstream change detection

Date: 2026-12-17. Status: implemented on branch `feat/release-guards`, not merged. The assumptions below were approved as written.

## Problem

A maintainer reviews an app once, when its manifest is added. After that, the Registry workflow's daily full build picks up each project's newest GitHub release, and nobody reviews it. If someone takes over a maintainer's account, they can upload a malicious build together with its checksum. Rustyard then marks it "verified", and auto-update installs it with no prompt. There is no way to pull a bad release once it is in the index.

## Design

Three guards. All are enforced **in the registry builder**, so they protect every client, including versions released before this change. Clients also get a `blocked` list, so new versions can warn people who already installed a bad build.

1. **Kill switch.** A reviewed file, `registry/security.toml`, lists blocks:

   ```toml
   [[block]]
   app = "foo"
   versions = ["v1.4.0"]    # omit to block the whole app
   reason = "Release v1.4.0 was uploaded from a compromised account."
   date = "2026-12-17"
   ```

   The builder never selects a blocked version. It falls back to the newest release that isn't blocked. A whole-app block drops the app from the index. The index carries the list in a new top-level `blocked` field. `Index` doesn't deny unknown fields, so older clients ignore it. A push to `main` that touches `registry/**` already rebuilds and publishes the index, so a block goes live in minutes. Open clients pick it up at their next sync.

2. **Release cooldown.** The builder offers a release only after it has been published for `COOLDOWN_DAYS` (3). If the newest release is younger, it falls back to the newest stable release with files that is old enough. A project with no release old enough keeps its newest release, so new apps still work. A maintainer can let one version through early, for example an urgent security fix:

   ```toml
   [[allow]]
   app = "foo"
   version = "v1.4.1"
   ```

   Rustyard's own releases are exempt.

3. **Upstream change detection.** `Meta` gains `repo_id` and `owner_id`. On every lookup, the builder compares against the previous index:

   | Change | Action |
   |---|---|
   | Repository id differs (deleted and re-created, or a different repo) | **Hold** |
   | Owner id differs (transferred) | **Hold** |
   | Same version tag, but an asset with the same name has a different digest | **Hold** |
   | Repository renamed, same owner and id | Warn |
   | Checksum files existed before and are gone now | Warn |
   | Installs switch from a portable download to an installer that needs admin rights | Warn |

   **Hold** means the builder keeps the previous index entry unchanged and reports it. A maintainer clears a hold with an `[[accept]]` entry in `security.toml` that names the app and the new `repo_id` or `owner_id`. Holds and warnings go to an `alerts.md` file. The workflow opens one GitHub issue per app (labelled `registry-alert`), or comments on the existing one.

### Changes made while building

- The cooldown never takes an application back to an older release than the index already offered. Without this, the first run would have moved apps whose newest release was already published back by one version.
- If the older release has no files the manifest can install (file names changed between releases), the builder uses the newer one. It treats that release as still in its cooldown, so it reaches only new applications.
- Auto-update stays on for an app with a pulled copy installed: the update it gets is to a release that isn't pulled, which is the fix.

### Assumptions (approved)

- The cooldown is 3 days.
- A held app keeps offering its last good version and isn't hidden.
- Alerts are GitHub issues in `rustyardorg/rustyard`, not email or Discord.

## Tasks

Each task leaves `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` green.

### 0. Clear the uncommitted work

The working tree has uncommitted changes in `pkgmgr.rs`, `self_update.rs`, `cli.rs` and `gui/*`. Commit or stash them before starting. Tasks 9 and 10 touch `cli.rs` and `gui/library.rs`.
**Done when:** `git status` is clean on a new branch.

### 1. Policy file: parse and validate offline

- New `crates/core/src/policy.rs` with `Policy { block, allow, accept }` and `deny_unknown_fields`.
- `rustyard-registry validate` reads `registry/security.toml` (an empty file is valid). It rejects blocks that name an unknown app, an empty `reason`, or a `date` that isn't a date.
- Add an empty `registry/security.toml` with a comment that explains the format.

**Done when:** unit tests cover a valid file, an unknown field, an unknown app id and a missing reason, and `validate registry` passes.

### 2. `blocked` in the index, readable by older clients

- Add `Index.blocked: Vec<Block>` with `#[serde(default, skip_serializing_if = "Vec::is_empty")]`.
- Add `Index::blocks(id, version) -> Option<&Block>`.

**Done when:** a test serialises an index with a block and parses it back. A second test parses it with a copy of the current `Index` struct that has no `blocked` field, which shows that older clients still accept it.

### 3. Release selection with cooldown, blocks and allows (risky: do early)

- Keep `github::latest_release` as the first call, so behaviour stays the same when nothing applies.
- Add a pure function `pick_release(latest, recent, now, policy, id) -> Option<Release>`. It returns `latest` unless `latest` is blocked or younger than the cooldown and not allowed. Otherwise it returns the newest stable release with files from `releases?per_page=20` that passes the same tests. If none qualifies and the problem was only age, it returns `latest`. If the problem was a block, it returns `None`.
- The extra request is made only when `latest` doesn't qualify.

**Done when:** unit tests cover these cases:
- a young `latest` falls back to an older release
- an allowed young `latest` is kept
- a blocked `latest` falls back
- a new project with only young releases keeps `latest`
- everything blocked gives no release

Then run a full `build` with `GITHUB_TOKEN` locally and diff `latest_version` per app against the published `index.json`. Only apps with a release under 3 days old may differ.

### 4. Builder applies blocks

- Drop apps with a whole-app block. Copy all blocks into `index.blocked`.
- `check` prints "held back by cooldown: vX (published …)" lines, so pull request authors see why.

**Done when:** a test builds an index from fixture manifests with a whole-app block, and the app is missing while its block is present.

### 5. Full builds also read the previous index

- Today the daily full run builds without `previous.json`, so it has nothing to compare against.
- Change the CLI to `build <dir> <out> [previous.json] [--full]`. `--full` looks up every app but still reads `previous.json` for comparisons.
- In `registry.yml`, always download the previous index and pass `--full` when `FULL` is true.

**Done when:** the tests for `reuse` still pass, a new test shows `--full` looks up unchanged manifests, and the workflow YAML passes `actionlint`.

### 6. Pin repository identity and detect changes

- Add `id` to `github::Repo` and `digest` comparison helpers. Add `repo_id` and `owner_id` to `Meta` (`serde(default)`, so old indexes parse).
- Add a pure `compare(previous: &App, fresh: &App, policy) -> Verdict { hold: Vec<String>, warn: Vec<String> }`.
- On a hold, `build` keeps `previous` and records the reason. An `[[accept]]` that matches the new ids turns that hold into a note.
- An app whose previous entry has no `repo_id` (the first run after this change) is recorded without comparing.

**Done when:** unit tests cover each row of the table above, an accepted hold, and the first run with no previous ids.

### 7. Alerts reach a person

- `build` writes `alerts.md` next to `out.json`: one section per app with the holds and warnings.
- The `registry.yml` publish job gets `issues: write`. For each app in `alerts.md` it finds an open issue titled `Registry alert: <id>` with `gh issue list --label registry-alert --search`, then comments on it or creates it.
- The run summary (`$GITHUB_STEP_SUMMARY`) gets the same text.

**Done when:** a manual `workflow_dispatch` run on a branch, with a temporary test alert, opens one issue, and a second run comments on that issue instead of opening another. Remove the test alert afterwards.

### 8. Record the download's SHA-256 in receipts

- Add `Receipt.sha256: Option<String>` (`serde(default)`), filled from the digest computed during verification.
- Let `[[block]]` also take `sha256 = [...]`, so a block can name an exact file even when the version tag was reused.

**Done when:** an install test checks that the receipt has the digest, and old receipts without it still load.

### 9. Clients refuse blocked installs and updates

- `install::plan` returns an error with the block's reason for a blocked app, version or digest.
- `install::updates` skips blocked targets. The builder already prevents them; this is a second check.

**Done when:** core tests show that installing a blocked version fails with the reason and that `updates` doesn't offer it.

### 10. Clients warn about installed blocked copies

- Add `Index::blocked_installs(&[Receipt]) -> Vec<(&Receipt, &Block)>`, matching on id, version or sha256.
- CLI: `list`, `update` and `sync` print a warning with the reason and the `rustyard uninstall <id>` command.
- GUI: the Installed page shows the reason on the app's row next to the Uninstall button.

**Done when:** a core unit test covers the matching. Check the CLI output by hand with a local index that blocks an installed app (`RUSTYARD_HOME` in the scratchpad). Check the GUI row in a screenshot.

### 11. Docs

- `docs/HOW-IT-WORKS.md`, Security section: the cooldown, holds and blocks, and that a block reaches open clients at their next sync.
- `CONTRIBUTING.md`: a maintainer section on how to block, allow early and accept an identity change.
- `SECURITY.md`: say that a malicious app or release should be reported privately here, even though bugs in listed apps are out of scope.

**Done when:** the docs describe what the code does, with no claims about features that don't exist.

### 12. Final check

`cargo fmt`, `clippy` and `test` on the workspace, `validate registry`, a local full `build` with the diff from task 3, and the e2e script on one platform.

## Out of scope

- Malware scanning (ClamAV, YARA, VirusTotal).
- Checking build attestations and signatures (minisign, Sigstore).
- Stricter admission rules for new apps (repo age, lookalike names).
- Cooldown for package-manager and Cargo installs. Those follow their own channels, and `cargo install` takes the newest crate. Pinning `--version` could come later.
- A "Report this app" button in the GUI.
