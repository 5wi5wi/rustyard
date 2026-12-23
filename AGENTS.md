# Agent instructions

## Rewriting code in Rust

Every rewrite, port or migration of code into Rust in this repository uses
[rust-anything](https://github.com/erkamyaman/rust-anything) and its `rust-anything` skill. Do not
port by hand without it.

- **Claude Code:** `.claude/settings.json` enables the `rust-anything` plugin from the
  `erkamyaman/rust-anything` marketplace. The plugin brings the skill and the MCP server
  (`rust-anything mcp`). Accept the marketplace and plugin when Claude Code asks.
- **Codex, Cursor, OpenCode:** run `rust-anything setup` once. It registers the MCP server and
  copies the skill into each agent's skills folder.
- **The CLI must be on PATH:** `cargo install rust-anything` or `npm install -g rust-anything`.
  `rust-anything doctor` checks the runtimes, agent setup and MCP server.

How to port:

1. Load the `rust-anything` skill before writing any Rust and follow its workflow: `analyze`,
   `bridge`, `record` the original, port one unit at a time, then `build`, `diff` and `gate`.
2. Read the skill's file for the source language in `languages/` before porting a unit.
3. For a whole app, follow the skill's `whole-app.md`. For a new Rust CLI with nothing to port,
   follow `new-app.md`.
4. A unit is done only when `gate` passes. Report accepted differences and known failures from the
   gate report.
5. If rust-anything does not support the language or the case, stop and say so before porting
   another way.

## Comments

Write no comments in Rust or CSS. Make the code say it with a name, a smaller function, a type or a
test. The exceptions and their markers are in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md#comments).

- Run `cargo xtask comments` before you finish. The Comments workflow fails on what it finds.
- `EXTERNAL:` is for facts we cannot change. Never use it to get a comment about our own code past
  the check: fix the code, or delete the comment.
- Do not loosen the check in `crates/xtask/src/comments.rs` to make a change pass.

## Merging a pull request that adds an app

The New app check decides whether an app is safe to list; an agent does not. Before merging such a
pull request, read the check's comment and tell the user each check that is not ✅. Do not merge
one whose VirusTotal or Source review is 👀 or ❌ until the user has read that list and still says
to merge. The other checks only inform.
