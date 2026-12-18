# api.rustyard.store

A Cloudflare Worker with Rustyard's search API and a read-only remote MCP server. It installs nothing. Installing goes through `rustyard install <id>` or the local MCP server, `rustyard mcp`.

## What it serves

| Request | Answer |
|---|---|
| `GET /v1/search?q=&os=&category=&limit=` | Apps ranked the way `rustyard search` ranks them. Searching for a program you use (`vscode`, `grep`) finds what replaces it. |
| `GET /v1/apps/<id>` | One app with its release files, as in `rustyard.store/api/v1/apps/<id>.json`. |
| `GET /v1/alternatives/<program>` | A program from `incumbents.json`, by id, name or alias, with its Rust alternatives. |
| `POST /mcp` | MCP over streamable HTTP, stateless, JSON responses. Tools: `search_apps`, `get_app`, `find_alternatives`, `list_categories`. |
| `GET /` | Links to the docs and the OpenAPI file. `GET /openapi.json` redirects to it. |

The contract is `site/openapi.json`, published as `https://rustyard.store/api/v1/openapi.json`. Errors are JSON: `{"error": "..."}`. Every response allows any origin.

The Worker reads `index.json`, `apps.json` and `incumbents.json` from `DATA_URL` (`https://rustyard.store/api/v1`, written by `rustyard-site`). It keeps them in memory and checks for a new version at most every 10 minutes, with `If-None-Match`. It keeps the copy it has when a fetch fails, times out (10 s), returns 404, is larger than 16 MB, has a record without the fields search reads, or lists fewer than half the apps of the copy it has.

Search is a TypeScript port of `crates/core/src/search.rs` (`src/search.ts`). Change both together. `scripts/parity.mjs` runs `rustyard search --json` and the port on the same queries and fails on any difference.

## Privacy and limits

- No query, path or request body is logged. `observability` is off in `wrangler.jsonc`, so there are no Workers Logs or traces. Errors are logged without the request.
- 60 requests a minute per IPv4 address or IPv6 /64 (`CF-Connecting-IP`), through the Workers Rate Limiting binding. Over the limit: `429` with `Retry-After: 60`.
- MCP takes one message per request, up to 64 KB. JSON-RPC batches get a `400`: MCP 2025-06-18 dropped them, and they would let one request run 100 tool calls.
- Queries, program names and categories are capped at 200 characters.
- Cloudflare's own zone analytics for rustyard.store still see requests to the domain, and anyone with access to the Cloudflare account can watch live requests with `wrangler tail`.

## Run and test

Needs Node 22.18 or later, and a Rust toolchain for the test fixtures.

```sh
npm ci
npm run typecheck
npm test                 # builds test/fixtures/ from registry/index.json first
```

The tests run in the Workers runtime (`@cloudflare/vitest-plugin`) and serve `test/fixtures/` in place of rustyard.store. `npm run fixtures` rebuilds the fixtures by hand.

Search parity with the CLI:

```sh
cargo build -p rustyard --no-default-features
npm run parity -- ../target/debug/rustyard
```

Locally, against the fixtures:

```sh
python3 -m http.server 8788 --directory test/fixtures &
npx wrangler dev --var DATA_URL:http://127.0.0.1:8788
curl 'http://localhost:8787/v1/search?q=vscode'
```

## Deploy

`.github/workflows/worker.yml` tests every change and deploys from `main` when `worker/` changed. Only the deploy step gets the token; `npm ci --ignore-scripts` runs without it. Deploys run once these are set in the repository:

- secret `CLOUDFLARE_API_TOKEN`: may edit Workers scripts and routes on the rustyard.store zone
- variable (or secret) `CLOUDFLARE_ACCOUNT_ID`

By hand: `CLOUDFLARE_ACCOUNT_ID=... npx wrangler deploy`. The Worker answers only on the custom domain `api.rustyard.store`; `workers.dev` and preview URLs are off.
