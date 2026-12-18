# MCP server for AI agents

Rustyard speaks the [Model Context Protocol](https://modelcontextprotocol.io), so Claude, ChatGPT, Codex, Cursor and other agents can search the registry, recommend Rust alternatives and install apps for you. There are two servers.

| | Local: `rustyard mcp` | Remote: `https://api.rustyard.store/mcp` |
|---|---|---|
| **For** | Agents that run on your computer: Claude Code, Codex, Cursor | Agents that can't run programs: claude.ai, ChatGPT |
| **Transport** | stdio | Streamable HTTP |
| **Can install apps** | Yes, with your approval | No, read-only |
| **Needs** | Rustyard installed | Nothing. No key, no account |

## Local MCP server

Comes with Rustyard. Add it to Claude Code:

```bash
claude mcp add rustyard -- rustyard mcp
```

For Codex, add this to `~/.codex/config.toml`:

```toml
[mcp_servers.rustyard]
command = "rustyard"
args = ["mcp"]
```

Any other client: run `rustyard mcp` as a stdio MCP server.

| Tool | What it does | Changes your computer |
|---|---|---|
| `search` | Search the registry. A program name (`vscode`, `grep`) finds what replaces it. | No |
| `info` | One app: what it replaces, platforms, license, release files with SHA-256, and what installing would do here. | No |
| `list_installed` | Apps Rustyard installed, with available updates. | No |
| `oxidize` | Programs on this computer that have a Rust alternative. | No |
| `install` | Install an app the user asked for. | Yes |
| `update` | Update an app Rustyard installed. | Yes |
| `uninstall` | Remove an app Rustyard installed. | Yes |

Each change needs your approval. The server refuses downloads without a checksum, system installers, anything that needs administrator rights and package managers other than Homebrew, and returns the command for you to run yourself instead. The full rules are in [How Rustyard works](HOW-IT-WORKS.md#for-ai-agents).

## Remote MCP server

A read-only server at `https://api.rustyard.store/mcp`, listed in the [official MCP Registry](https://registry.modelcontextprotocol.io) as `io.github.rustyardorg/rustyard`. In claude.ai or ChatGPT, add it as a custom connector with that URL. In Claude Code:

```bash
claude mcp add --transport http rustyard-web https://api.rustyard.store/mcp
```

| Tool | What it does |
|---|---|
| `search_apps` | Search the registry. A program name finds what replaces it. Takes `os` and `category`. |
| `get_app` | One app with its release files. |
| `find_alternatives` | A program by name or alias, with its Rust alternatives. |
| `list_categories` | The categories and how many apps each has. |

It runs on the same Cloudflare Worker as the [REST API](API.md).
