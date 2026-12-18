# REST API and data files

Rustyard's catalog is open to scripts and agents in two forms: a search API, and the whole registry as static JSON files. Neither needs a key or an account, and both allow any origin.

- [REST API](#rest-api)
- [Data files](#data-files)

## REST API

A public, read-only JSON API at `https://api.rustyard.store`. CORS is open to any origin and queries are not logged. It runs the same search code as the `rustyard` CLI, so results rank the same.

| Endpoint | Returns |
|---|---|
| `GET /v1/search?q=&os=&category=&limit=` | Apps ranked by relevance. `os` (`windows`, `macos`, `linux`) ranks apps for that system first, `category` filters, `limit` is 1–100. |
| `GET /v1/apps/{id}` | One app with its release files, SHA-256 digests and [compatibility tests](HOW-IT-WORKS.md#compatibility-tests). |
| `GET /v1/alternatives/{program}` | A program, by id, name or alias, with its Rust alternatives. |
| `POST /mcp` | The [remote MCP server](MCP.md#remote-mcp-server). |

```console
$ curl -s 'https://api.rustyard.store/v1/search?q=vscode&limit=2'
{"items":[{"id":"zed","name":"Zed","alternative_to":{"name":"VS Code","relation":"partial"},
  "latest_version":"v1.33.0","install":"rustyard install zed", ...},
  {"id":"lapce","name":"Lapce","alternative_to":{"name":"VS Code","relation":"partial"}, ...}]}
```

The contract is [`openapi.json`](https://rustyard.store/api/v1/openapi.json) (OpenAPI 3.1). Errors are JSON (`{"error": "..."}`). The limit is 60 requests a minute per IP address.

The API is a Cloudflare Worker written in Rust and compiled to WebAssembly. [`worker/README.md`](../worker/README.md) covers how it is built, run and deployed.

## Data files

The whole [registry](REGISTRY.md) is published as JSON on rustyard.store and rebuilt after every change. No rate limit.

| File | Contents |
|---|---|
| [`/api/v1/apps.json`](https://rustyard.store/api/v1/apps.json) | Every application |
| `/api/v1/apps/{id}.json` | One application with its release files, SHA-256 digests and compatibility tests (`tested`) |
| [`/api/v1/incumbents.json`](https://rustyard.store/api/v1/incumbents.json) | Programs that have a Rust alternative, such as VS Code, grep and Postman |
| [`/api/v1/categories.json`](https://rustyard.store/api/v1/categories.json) | Categories and app counts |
| [`/api/v1/index.json`](https://rustyard.store/api/v1/index.json) | The registry index Rustyard itself reads |
| [`/badge/apps.json`](https://rustyard.store/badge/apps.json) | The number of apps, as a [shields.io endpoint](https://shields.io/badges/endpoint-badge) |
| [`/badge.svg`](https://rustyard.store/badge.svg) | The **Listed on Rustyard** badge for app READMEs |
| [`/api/v1/openapi.json`](https://rustyard.store/api/v1/openapi.json) | OpenAPI description of the files and the API |

Records carry `"schema": 1`. Within a schema version, fields are only added, never renamed or removed. The CLI gives the same records: add `--json` to `rustyard search`, `info` or `list`. More at [rustyard.store/agents](https://rustyard.store/agents/).
