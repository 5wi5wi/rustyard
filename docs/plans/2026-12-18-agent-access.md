# Plan: public API, MCP servers and agent access

Date: 2026-12-18. Status: implemented on branch `feat/agent-access`, not merged. Deploying the Worker waits for a Cloudflare API token (task 6).

## Problem

Agents (Claude Code, Codex, Cursor, claude.ai, ChatGPT) can only reach Rustyard by scraping rustyard.store or reading `llms.txt`. They cannot search the registry with Rustyard's own ranking, ask "what replaces Postman?" and get structured data back, or install an app through a tool call. The registry is already public data (`index.json` on the `registry` release), but it has no documented, versioned, agent-friendly shape.

## Decisions (Mikkel, 2026-12-18)

- **Hosting:** a Cloudflare Worker serves a search API and a remote MCP endpoint. The static data stays on rustyard.store (GitHub Pages, already behind Cloudflare).
- **Local MCP scope:** search and install. Agents may install, update and uninstall through the local MCP server, with the safeguards below.

## Design

Three layers. Each works without the next one.

```
registry/apps/*.toml ─▶ index.json (registry release, attested)
                          │
                          ├─▶ rustyard-site ─▶ rustyard.store/api/v1/*.json   1. public data (static)
                          │                         │
                          │                         └─▶ Cloudflare Worker      2. search API + remote MCP
                          │                              api.rustyard.store       (read-only)
                          │
                          └─▶ rustyard (on the user's computer) ─▶ rustyard mcp  3. local MCP (stdio)
                                                                                    search + install
```

### 1. Public data on rustyard.store

`rustyard-site` writes these next to the pages, from the same `index.json`:

| Path | Contents |
|---|---|
| `/api/v1/index.json` | The registry index, byte for byte as published (keeps its attestation valid) |
| `/api/v1/apps.json` | One record per app: id, name, description, category, what it replaces (name, direct/partial), platforms, latest version and date, stars, license, Rust share, repository, homepage, page URL, CLI install command, blocked status |
| `/api/v1/apps/<id>.json` | The full record, plus resolved downloads per platform and how each is verified |
| `/api/v1/incumbents.json` | Every program Rustyard knows a replacement for, with aliases and the app ids that replace it |
| `/api/v1/categories.json` | Categories with counts |
| `/api/v1/openapi.json` | OpenAPI 3.1 for these files and the Worker endpoints |

- The records are a stable public schema (`"schema": 1`), separate from the internal index format, so the index can change without breaking agents.
- `llms.txt` gets a "For agents" section that points at the API, the MCP endpoint and the setup lines.
- GitHub Pages already sends `Access-Control-Allow-Origin: *`. Check this on the live site before relying on it.

### 2. Cloudflare Worker: search API and remote MCP

A TypeScript Worker in `worker/`, deployed to `api.rustyard.store`. Read-only.

| Endpoint | Purpose |
|---|---|
| `GET /v1/search?q=&os=&category=&limit=` | Rustyard's ranking: searching "vscode" finds what replaces it; names, binaries and descriptions also match |
| `GET /v1/apps/<id>` | Same as the static file, for clients that only know the API host |
| `GET /v1/alternatives/<program>` | Direct and partial replacements for a program |
| `POST /mcp` | MCP over streamable HTTP, stateless |

MCP tools, all `readOnlyHint: true`: `search_apps`, `get_app`, `find_alternatives`, `list_categories`. Tool results carry the page URL and the CLI command, so an agent can hand the user a link or install through the local server.

- **Data:** the Worker fetches `rustyard.store/api/v1/index.json` with `If-None-Match`, keeps it in module memory, and revalidates at most every 10 minutes. 185 apps (737 KB) fit in memory; no D1 or KV.
- **Search:** a TypeScript port of `crates/core/src/search.rs`. The core crate can't target wasm without splitting `registry.rs` from networking, receipts and self-update, which is a larger change than the port. A parity test in CI runs `rustyard search --json` and the Worker's search over a fixed list of queries against the same index and fails on any difference in order.
- **Privacy:** no query logging. Workers Logs and observability stay off; errors are logged without the query string. Say so in the API docs.
- **Abuse:** Workers Rate Limiting binding, per IP (start at 60 requests a minute).
- **Deploy:** `.github/workflows/worker.yml` deploys on changes to `worker/**` with a `CLOUDFLARE_API_TOKEN` secret scoped to Workers on the rustyard.store zone.

### 3. Local MCP: `rustyard mcp`

A new subcommand of the existing binary. It speaks MCP over stdio and works with or without the `gui` feature.

- **Protocol:** JSON-RPC 2.0, newline-delimited, MCP `2025-06-18`. Written by hand on `serde_json`, synchronous, with no new dependencies. The official Rust SDK (`rmcp`) pulls in tokio, and the release profile is tuned for size; stdio MCP needs only `initialize`, `tools/list`, `tools/call`, `ping` and `elicitation/create`.
- **Read tools** (`readOnlyHint: true`): `search`, `info`, `list_installed`, `oxidize` (the scan only).
- **Change tools** (`destructiveHint: true`): `install`, `update`, `uninstall`. `replace` and `restore` are left out of the first version: they edit the user's shell profile.

Safeguards for change tools:

1. If the client supports elicitation, Rustyard asks the user through it with the same summary the CLI prompt shows (app, version, file, how it is verified). No answer, no install.
2. If it does not, the tool relies on the agent's own approval prompt for the tool call.
3. In both cases the tool refuses, and returns the command for the user to run, when the download is unverified, when it needs admin rights (MSI, setup `.exe`, PKG, DEB, RPM, `pkexec`), or when the release is blocked in `security.toml`.
4. Results report what happened: files installed, checksum source, where it went.

Setup lines for the README:

```bash
claude mcp add rustyard -- rustyard mcp
claude mcp add --transport http rustyard-web https://api.rustyard.store/mcp
```

Codex (`~/.codex/config.toml`):

```toml
[mcp_servers.rustyard]
command = "rustyard"
args = ["mcp"]
```

### Also: `--json` on the CLI

`rustyard search`, `info` and `list` get `--json`, using the same public record shape as `/api/v1/apps.json`. Agents with only a shell get structured output, and the Worker parity test needs it.

### Changes made while building

- Package-manager commands that run without a terminal (GUI, `rustyard mcp`) send their output to stderr. On stdout it would have broken MCP messages; the GUI shows neither.
- The Worker uses the official `@modelcontextprotocol/sdk` with its web-standard streamable HTTP transport, one server per request, and the `@cfworker/json-schema` validator (ajv does not run on Workers). Cloudflare's `agents` package would have brought the whole Agents SDK for four tools.
- The Worker's search also takes `category`, applied after ranking. Bad `os` or `limit` values get a 400.
- The parity check compares full records for 29 queries, not only the order of ids.

### Later the same day: the Worker in Rust

Mikkel asked for the MCP server, the API and the registry data to be Rust throughout. The TypeScript Worker (deployed once, 18 December) was replaced:

- `crates/core` builds for `wasm32-unknown-unknown` with `--no-default-features`: the `net` feature (reqwest) is off there, and requests and process launches fail with an error instead.
- `crates/api` (new) answers every request: REST, MCP over stateless HTTP and the checks on a new `index.json`. It calls `search::search` and `api::*` directly, so the port and the parity check are gone.
- `worker/` is a thin `workers-rs` shell. It reads only `index.json` (attested) instead of `apps.json`, `incumbents.json` and per-app files.
- Before switching, the Rust Worker answered 43 requests (search, filters, apps, alternatives) byte for byte the same as the live TypeScript one.
- `search.rs` builds each app's description words once per query, so long queries no longer cost one pass per word (same results on 4,698 searches).

## Tasks

### 0. Branch

`feat/agent-access` from `main`.

### 1. Public record type and `--json`

Add the public record (`api::AppRecord`, `api::Incumbent`, ...) in `crates/core`, built from `Index`. `--json` on `search`, `info`, `list`. Tests: record built from the bundled index, JSON shape snapshot.

### 2. Static API files

`rustyard-site` writes the `/api/v1/*` files and `openapi.json`, and adds the "For agents" section to `llms.txt`. Tests: every app has a file, ids are safe as paths, `index.json` is unchanged bytes. Check CORS on the live site.

### 3. `rustyard mcp` read tools

Stdio loop, `initialize` (capabilities, server info, instructions), `tools/list`, `tools/call` for the read tools, `ping`, clean exit on EOF. Tests: JSON-RPC transcripts in, responses out.

### 4. `rustyard mcp` change tools (risky: do early after 3)

`install`, `update`, `uninstall` with elicitation and the refusal rules. Reuse the CLI's install paths, not a copy. Tests in an isolated `RUSTYARD_HOME`: refuse unverified, refuse admin installers, refuse blocked, elicitation declined installs nothing.

### 5. Worker

Scaffold `worker/` (Wrangler, TypeScript, vitest). Data loader with ETag, search port, REST endpoints, MCP endpoint, rate limiting. Parity test against `rustyard search --json` in CI.

### 6. Deploy (needs Mikkel)

- Which Cloudflare account holds rustyard.store.
- An API token with Workers edit on that account and zone, saved as `CLOUDFLARE_API_TOKEN` in `rustyardorg/rustyard`.
- Custom domain `api.rustyard.store` on the Worker.

### 7. Docs

README "Use with AI agents" section, HOW-IT-WORKS (data flow, what the Worker sees), API docs page on rustyard.store, CONTRIBUTING note that the public schema is versioned.

### 8. Final check

MCP Inspector against `rustyard mcp` and `api.rustyard.store/mcp`. Real runs in Claude Code and Codex: search, install an app in an isolated home, uninstall it. fmt, clippy, tests, registry validation, Worker tests.

## Out of scope

- Other MCP directories. The official MCP Registry lists the remote server as `io.github.rustyardorg/rustyard` (`server.json`).
- `replace`/`restore` through MCP.
- Write access to the registry through the API (adding apps stays a pull request).
- A database server. The data is 185 records; static JSON and an in-memory Worker cover it.
