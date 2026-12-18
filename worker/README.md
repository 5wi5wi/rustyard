# api.rustyard.store

A Cloudflare Worker with Rustyard's search API and a read-only remote MCP server, written in Rust and compiled to WebAssembly. It installs nothing. Installing goes through `rustyard install <id>` or the local MCP server, `rustyard mcp`.

## How it is built

| Part | What it does |
|---|---|
| `crates/core` | Registry, search and the public records. The same code the CLI, the app and the site generator use. Built without its `net` feature here: the Worker fetches through the Workers runtime. |
| `crates/api` | Every answer: the REST endpoints, the MCP server and the checks on new registry data. Plain Rust, tested with `cargo test`. |
| `worker/src/lib.rs` | The Workers shell: keeps the index in memory, rate-limits, reads the request, writes the response. |

Because search and records come from `crates/core`, the API ranks exactly like `rustyard search`. There is no second implementation to keep in step.

## What it serves

| Request | Answer |
|---|---|
| `GET /v1/search?q=&os=&category=&limit=` | Apps ranked the way `rustyard search` ranks them. Searching for a program you use (`vscode`, `grep`) finds what replaces it. |
| `GET /v1/apps/<id>` | One app with its release files, as in `rustyard.store/api/v1/apps/<id>.json`. |
| `GET /v1/alternatives/<program>` | A program, by id, name or alias, with its Rust alternatives. |
| `POST /mcp` | MCP over streamable HTTP, stateless, JSON responses. Tools: `search_apps`, `get_app`, `find_alternatives`, `list_categories`. |
| `GET /` | Links to the docs and the OpenAPI file. `GET /openapi.json` redirects to it. |

The contract is `site/openapi.json`, published as `https://rustyard.store/api/v1/openapi.json`. Errors are JSON: `{"error": "..."}`. Every response allows any origin.

The Worker reads `index.json` from `DATA_URL` (`https://rustyard.store/api/v1`, the attested registry index the site republishes). It keeps it in memory and checks for a new version at most every 10 minutes, with `If-None-Match`. It keeps the copy it has when a fetch fails, times out (10 s), returns 404, is larger than 16 MB, fails the checks the CLI applies to a downloaded index, is older than the copy in use, or lists fewer than half the apps or programs.

## Privacy and limits

- No query, path or request body is logged. `observability` is off in `wrangler.jsonc`, so there are no Workers Logs or traces. Errors are logged without the request.
- 60 requests a minute per IPv4 address or IPv6 /64 (`CF-Connecting-IP`), through the Workers Rate Limiting binding. Over the limit: `429` with `Retry-After: 60`.
- MCP takes one message per request, up to 64 KB. JSON-RPC batches get a `400`: MCP 2025-06-18 dropped them, and they would let one request run many tool calls.
- Queries, program names and categories are capped at 200 characters.
- Cloudflare's own zone analytics for rustyard.store still see requests to the domain, and anyone with access to the Cloudflare account can watch live requests with `wrangler tail`.

## Run and test

```sh
cargo test -p rustyard-api                    # from the repository root
cd worker
rustup target add wasm32-unknown-unknown
cargo install worker-build@0.9.0
npx wrangler dev                              # builds, then serves on localhost:8787
curl 'http://localhost:8787/v1/search?q=vscode'
```

`wrangler dev` reads the live registry data from rustyard.store. `--var DATA_URL:http://127.0.0.1:8788` points it at a local folder with an `index.json` instead.

## Deploy

`.github/workflows/worker.yml` tests every change and deploys from `main` when `worker/`, `crates/api` or `crates/core` changed. It builds before the token is in any environment, then uploads `build/` with `RUSTYARD_PREBUILT=1` so the deploy step runs no build. Deploys run once these are set in the repository:

- secret `CLOUDFLARE_API_TOKEN`: Workers Scripts Edit on the account, Workers Routes Edit on the rustyard.store zone
- variable (or secret) `CLOUDFLARE_ACCOUNT_ID`

By hand: `CLOUDFLARE_ACCOUNT_ID=... npx wrangler deploy` (builds first). The Worker answers only on the custom domain `api.rustyard.store`; `workers.dev` and preview URLs are off.

## MCP Registry

`server.json` at the repository root lists the remote MCP server in the [official MCP Registry](https://registry.modelcontextprotocol.io) as `io.github.rustyardorg/rustyard`. Publishing under the organization's name needs an owner of `rustyardorg` and a personal access token (`ghp_…`) with `read:org`; the `gh` CLI's token and the device login are refused. To publish a new version, raise `version` in `server.json`, then run `mcp-publisher login github --token <token>` and `mcp-publisher publish` from the repository root.
