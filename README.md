<p align="center">
  <a href="https://rustyard.store"><picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/hero.png">
    <img src="docs/assets/hero.gif" width="800" alt="Containers labelled VS Code, grep and TeamViewer flip to Zed, ripgrep and RustDesk, then come together as the Rustyard logo. There's a Rust alternative for that.">
  </picture></a>
</p>

<h1 align="center">Rustyard</h1>

<p align="center"><b>The app store for software written in Rust.</b><br>
Desktop app, CLI, MCP server and public API for finding and installing Rust alternatives to the programs you use.</p>

<p align="center">
<a href="https://rustyard.store/get/"><b>Download</b></a> ·
<a href="https://rustyard.store">Browse the apps</a> ·
<a href="#mcp-server-for-ai-agents">MCP server</a> ·
<a href="#rest-api">API</a> ·
<a href="#the-registry">Registry</a> ·
<a href="CONTRIBUTING.md">Add an app</a>
</p>

<p align="center">
<a href="https://github.com/rustyardorg/rustyard/releases"><img src="https://img.shields.io/github/v/release/rustyardorg/rustyard?style=flat&colorA=111111&colorB=2ea44f&label=release" alt="Latest release"></a>
<a href="https://github.com/rustyardorg/rustyard/stargazers"><img src="https://img.shields.io/github/stars/rustyardorg/rustyard?style=flat&colorA=111111&colorB=dfb317&label=stars" alt="GitHub stars"></a>
<a href="registry/apps"><img src="https://img.shields.io/badge/apps-200%2B-111111?style=flat&colorA=111111&colorB=2ea44f" alt="Applications in the registry"></a>
<a href="#mcp-server-for-ai-agents"><img src="https://img.shields.io/badge/MCP-local%20%2B%20remote-111111?style=flat&colorA=111111&colorB=8a63d2" alt="MCP server, local and remote"></a>
<a href="https://rustyard.store/api/v1/openapi.json"><img src="https://img.shields.io/badge/OpenAPI-3.1-111111?style=flat&colorA=111111&colorB=6ba539" alt="OpenAPI 3.1"></a>
<a href="#license"><img src="https://img.shields.io/badge/license-MIT-111111?style=flat&colorA=111111&colorB=007ec6" alt="MIT license"></a>
</p>

---

**Rustyard** is a free, open-source app store and package manager for applications written in Rust. Type the name of a program you already use, such as VS Code, grep or TeamViewer, and Rustyard shows the Rust alternatives (Zed, ripgrep, RustDesk), how closely each one replaces it, and what it can't do yet. One click installs it on Windows, macOS or Linux, checked against its published checksum.

The same catalog is open to scripts and AI agents: a built-in **MCP server** for Claude Code, Codex and Cursor, a remote MCP server for claude.ai and ChatGPT, a **REST API** with an OpenAPI 3.1 description, and the full **registry** as JSON.

| | |
|---|---|
| **Catalog** | 200+ Rust applications, mapped to 200+ programs they replace |
| **Platforms** | Windows 10/11, macOS 11+, Linux (x86-64 and ARM64) |
| **Interfaces** | Desktop app · CLI · local MCP server · remote MCP server · REST API · JSON data files |
| **Privacy** | No account, no telemetry, no background service. Works offline. API queries are not logged. |
| **Built with** | Rust, [iced](https://github.com/iced-rs/iced) (GPU via wgpu), Cloudflare Workers (Rust compiled to WebAssembly) |
| **License** | MIT |

## Contents

- [Features](#features)
- [Install](#install)
- [Usage](#usage)
- [MCP server for AI agents](#mcp-server-for-ai-agents)
- [REST API](#rest-api)
- [The registry](#the-registry)
- [Security](#security)
- [Rewrite your own app in Rust](#rewrite-your-own-app-in-rust)
- [FAQ](#faq)
- [Contributing](#contributing)
- [Team](#team) · [License](#license)

## Features

- **Search by the program you use.** Searching for `vscode`, `grep` or `postman` finds what replaces it. Each match says whether it is a direct or partial replacement.
- **Oxidize.** Scans your computer for installed programs that have a Rust alternative in the registry.
- **Replace.** Makes an old command open its Rust alternative (`ls` opens eza), and `rustyard restore` undoes it.
- **One native program.** No Electron, no browser engine. The GUI draws with the GPU and falls back to software rendering.
- **Installs into your user account.** No administrator rights for most apps. Every file Rustyard creates is recorded, and uninstall removes only those.
- **Verified downloads.** Each download is checked against the project's checksum, a SHA-256 pinned in the registry, or GitHub's upload digest. Rustyard tells you when there is none.
- **Updates.** One command or one click updates every app, including Rustyard itself.

## Install

| System | Runs on | Command |
|---|---|---|
| **Windows** | 10 and 11 · x64, Arm64 | `winget install Rustyard.Rustyard` ¹ |
| **macOS** | 11 or later · Apple silicon, Intel | `brew install --cask rustyardorg/tap/rustyard` |
| **Arch Linux** | x86-64, ARM64 | `yay -S rustyard-bin` ¹ |
| **Debian, Ubuntu** | Debian 12+, Ubuntu 22.04+ · x86-64, ARM64 | `sudo apt install ./rustyard_*.deb` ² |
| **Fedora, openSUSE** | Fedora, RHEL 10, openSUSE Tumbleweed, Leap 16 · x86-64, ARM64 | `sudo dnf install ./rustyard-*.rpm` ² |
| **Nix** | Linux x86-64 and ARM64, Apple silicon | `nix profile install github:rustyardorg/rustyard` |
| **From source** | Rust 1.88 or later | `cargo install --git https://github.com/rustyardorg/rustyard rustyard` ³ |

¹ Not listed yet. Until `winget search Rustyard.Rustyard` or `yay -Ss rustyard-bin` finds it, [download it](#download) instead.<br>
² Download the `.deb` or `.rpm` for your CPU from the [latest release](https://github.com/rustyardorg/rustyard/releases/latest) first. On openSUSE: `sudo zypper install --allow-unsigned-rpm ./rustyard-*.rpm`.<br>
³ On Linux, install `libxkbcommon-dev` and `libwayland-dev` first.

### Download

No package manager? Download Rustyard from [rustyard.store](https://rustyard.store/get/), unpack it and run it.

<details>
<summary>Which file to download</summary>

From the [latest release](https://github.com/rustyardorg/rustyard/releases/latest):

| System | x64 | ARM64 |
|---|---|---|
| Windows | `rustyard-v<version>-x86_64-pc-windows-msvc.zip` | `rustyard-v<version>-aarch64-pc-windows-msvc.zip` |
| macOS | `Rustyard-v<version>-macos-universal.zip` | same file |
| Linux | `rustyard-v<version>-x86_64-unknown-linux-gnu.tar.gz` | `rustyard-v<version>-aarch64-unknown-linux-gnu.tar.gz` |
| Debian, Ubuntu | `rustyard_<version>-1_amd64.deb` | `rustyard_<version>-1_arm64.deb` |
| Fedora, openSUSE | `rustyard-<version>-1.x86_64.rpm` | `rustyard-<version>-1.aarch64.rpm` |

Linux needs glibc 2.35 or later and X11 or Wayland. Every file has a `.sha256` next to it, and `gh attestation verify <file> --repo rustyardorg/rustyard` checks where it was built. The `.deb` and `.rpm` are not signed with a package key, and there is no APT or DNF repository yet.

</details>

<details>
<summary>Notes for macOS and NixOS</summary>

**macOS.** Since 0.8.1 the app is signed with a Developer ID and notarized by Apple, so it opens like any other app, from Homebrew or from the downloaded zip.

**NixOS.** Add `inputs.rustyard.url = "github:rustyardorg/rustyard";` to your flake and `inputs.rustyard.packages.${pkgs.stdenv.hostPlatform.system}.default` to `environment.systemPackages`. Most applications Rustyard installs are built for other Linux systems and need [`programs.nix-ld.enable = true;`](https://github.com/nix-community/nix-ld) to run.

</details>

<details>
<summary>Let an AI assistant install it</summary>

Paste this into an assistant that can run commands on your computer, such as Claude Code or another coding agent:

```text
Install Rustyard (https://github.com/rustyardorg/rustyard) on this computer.
1. Find the operating system, its version and the CPU (x64 or ARM64).
2. Use the first method that fits:
   - Windows 10 or 11: winget install Rustyard.Rustyard
   - macOS 11 or later with Homebrew: brew install --cask rustyardorg/tap/rustyard
   - Arch Linux: yay -S rustyard-bin (or paru -S rustyard-bin)
   - Debian 12+ or Ubuntu 22.04+: the .deb for this CPU, then sudo apt install ./<file>.deb
   - Fedora or RHEL 10: the .rpm for this CPU, then sudo dnf install ./<file>.rpm
   - openSUSE: the .rpm, then sudo zypper install --allow-unsigned-rpm ./<file>.rpm
   - Nix: nix profile install github:rustyardorg/rustyard
   - Anything else, or if a method fails or finds no Rustyard package: unpack the zip
     or tar.gz for this system and put the rustyard program (rustyard.exe on Windows)
     in a folder on PATH. On macOS, move Rustyard.app from the macos-universal zip to
     /Applications.
3. Take files from https://github.com/rustyardorg/rustyard/releases/latest and check
   each against its .sha256 file before using it.
4. Run rustyard --version to confirm it works, then tell me how to open it.
Ask me before running anything with sudo or administrator rights.
```

</details>

### Updates

Rustyard tells you when a new version is out. A downloaded copy [updates itself](docs/HOW-IT-WORKS.md#updates). A copy from the Homebrew cask updates with one click: Rustyard runs `brew upgrade --cask rustyardorg/tap/rustyard` for you and shows its progress. Other package managers update there, and the Updates page gives the command to copy: `winget upgrade --exact --id Rustyard.Rustyard`, `yay -Syu`, `nix profile upgrade rustyard`, or the new `.deb` or `.rpm`.

## Usage

Run `rustyard` to open the app. Everything it does also works in a terminal:

```bash
rustyard search vscode     # Rust alternatives to a program
rustyard install zed
rustyard update --all
rustyard oxidize           # programs on this computer that a Rust app can replace
rustyard replace eza       # `ls` opens eza; `rustyard restore eza` undoes it
rustyard uninstall zed
```

`rustyard --help` lists every command, and [How Rustyard works](docs/HOW-IT-WORKS.md#command-line) covers them in detail. Add `--json` to `search`, `info` or `list` for the same records the API returns.

## MCP server for AI agents

Rustyard speaks the [Model Context Protocol](https://modelcontextprotocol.io), so Claude, ChatGPT, Codex, Cursor and other agents can search the registry, recommend Rust alternatives and install apps for you. There are two servers.

| | Local: `rustyard mcp` | Remote: `https://api.rustyard.store/mcp` |
|---|---|---|
| **For** | Agents that run on your computer: Claude Code, Codex, Cursor | Agents that can't run programs: claude.ai, ChatGPT |
| **Transport** | stdio | Streamable HTTP |
| **Can install apps** | Yes, with your approval | No, read-only |
| **Needs** | Rustyard installed | Nothing. No key, no account |

### Local MCP server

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

Each change needs your approval. The server refuses downloads without a checksum, system installers, anything that needs administrator rights and package managers other than Homebrew, and returns the command for you to run yourself instead. [Details](docs/HOW-IT-WORKS.md#for-ai-agents).

### Remote MCP server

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

## REST API

A public, read-only JSON API at `https://api.rustyard.store`. No key, no account, CORS open to any origin, and queries are not logged. It runs the same search code as the `rustyard` CLI, so results rank the same.

| Endpoint | Returns |
|---|---|
| `GET /v1/search?q=&os=&category=&limit=` | Apps ranked by relevance. `os` (`windows`, `macos`, `linux`) ranks apps for that system first, `category` filters, `limit` is 1–100. |
| `GET /v1/apps/{id}` | One app with its release files and SHA-256 digests. |
| `GET /v1/alternatives/{program}` | A program, by id, name or alias, with its Rust alternatives. |
| `POST /mcp` | The [remote MCP server](#remote-mcp-server). |

```console
$ curl -s 'https://api.rustyard.store/v1/search?q=vscode&limit=2'
{"items":[{"id":"zed","name":"Zed","alternative_to":{"name":"VS Code","relation":"partial"},
  "latest_version":"v1.33.0","install":"rustyard install zed", ...},
  {"id":"lapce","name":"Lapce","alternative_to":{"name":"VS Code","relation":"partial"}, ...}]}
```

The contract is [`openapi.json`](https://rustyard.store/api/v1/openapi.json) (OpenAPI 3.1). Errors are JSON (`{"error": "..."}`). The limit is 60 requests a minute per IP address. The API is a Cloudflare Worker written in Rust and compiled to WebAssembly; [`worker/README.md`](worker/README.md) covers how it is built, run and deployed.

## The registry

The registry is the database behind Rustyard: every listed application, the programs each one replaces, and how to install it on each platform. It is open data, maintained in this repository through pull requests.

```
registry/apps/*.toml ──▶ Registry workflow ──▶ index.json ──▶ Rustyard app and CLI
  one file per app        validates, resolves    attested       rustyard.store/api/v1/*.json
                          releases and assets                   api.rustyard.store
```

Each application is a short TOML manifest in [`registry/apps`](registry/apps):

```toml
name = "ripgrep"
repository = "https://github.com/BurntSushi/ripgrep"
alternatives_to = ["grep", "ag", "ack"]
category = "terminal"
binaries = ["rg"]

[packages]
winget = "BurntSushi.ripgrep.MSVC"
homebrew = "ripgrep"
apt = "ripgrep"
cargo = "ripgrep"
```

Manifests are data only: unknown fields are rejected and there is no field for scripts or commands. For every app, CI checks that the repository exists, is open source and that Rust is its largest or second-largest language, picks the newest release, and confirms that each of the six target platforms resolves to exactly one release file. New apps also need a VirusTotal report for every file Rustyard would download, and apps from smaller or younger repositories are labelled New project, with what is known about the file shown before installing. The result is one compact `index.json` with a GitHub build-provenance attestation. [Acceptance rules](CONTRIBUTING.md#acceptance-rules).

### Download the registry

The whole registry is published as JSON on rustyard.store, rebuilt after every change. No key, no rate limit, any origin.

| File | Contents |
|---|---|
| [`/api/v1/apps.json`](https://rustyard.store/api/v1/apps.json) | Every application |
| `/api/v1/apps/{id}.json` | One application with its release files and SHA-256 digests |
| [`/api/v1/incumbents.json`](https://rustyard.store/api/v1/incumbents.json) | Programs that have a Rust alternative, such as VS Code, grep and Postman |
| [`/api/v1/categories.json`](https://rustyard.store/api/v1/categories.json) | Categories and app counts |
| [`/api/v1/index.json`](https://rustyard.store/api/v1/index.json) | The registry index Rustyard itself reads |
| [`/api/v1/openapi.json`](https://rustyard.store/api/v1/openapi.json) | OpenAPI description of the files and the API |

Records carry `"schema": 1`. Within a schema version, fields are only added, never renamed or removed. More at [rustyard.store/agents](https://rustyard.store/agents/).

## Security

Rustyard checks where software comes from, not what it does. Being open source or written in Rust does not make software safe.

- Downloads only over HTTPS, from sources in the reviewed registry.
- Each download is checked against a publisher checksum, a SHA-256 pinned in the registry, or GitHub's upload digest, and Rustyard shows which one before you approve. A mismatch deletes the download and installs nothing.
- Archives are unpacked with protection against path traversal and symlink tricks.
- Nothing is installed without your confirmation, and Rustyard never changes or removes a program it did not install.
- The registry index is validated on download and older copies are refused.

The full model is in [How Rustyard works](docs/HOW-IT-WORKS.md#security). To report a vulnerability, see [SECURITY.md](SECURITY.md).

## Rewrite your own app in Rust

No Rust alternative for a program you use? You can write one. [Rust Anything](https://github.com/erkamyaman/rust-anything) by [Erkam Yaman](https://github.com/erkamyaman) records what a program does, replays the same inputs against your Rust port and shows where the two differ. It works on TypeScript, JavaScript, Python, Go, C, Ruby, Java, Kotlin, PHP, C#, PowerShell and Swift, from one slow function up to a whole app. We use it for every Rust rewrite in this repository.

```bash
cargo install rust-anything
rust-anything analyze .     # which parts to move first
```

Start with its [README](https://github.com/erkamyaman/rust-anything#readme) and [porting guide](https://github.com/erkamyaman/rust-anything/blob/main/docs/porting-guide.md). It also ships a skill and an MCP server for Claude Code, Codex and other agents.

## FAQ

<details>
<summary><b>What is Rustyard?</b></summary>

A free, open-source app store for applications written in Rust. It runs on Windows, macOS and Linux as a desktop app and a command-line tool, and helps you find Rust alternatives to programs you already use, such as Zed for VS Code, ripgrep for grep and RustDesk for TeamViewer.

</details>

<details>
<summary><b>How is it different from <code>cargo install</code>?</b></summary>

`cargo install` compiles a crate from source and needs a Rust toolchain. Rustyard installs the prebuilt release files that projects publish, checks them against a checksum, and handles GUI apps, `.app` bundles, AppImages and Start menu entries. It uses Cargo only as a last resort when no prebuilt file fits. It also finds apps by the program they replace, which crates.io search does not.

</details>

<details>
<summary><b>Can AI agents use Rustyard?</b></summary>

Yes. Claude Code, Codex and Cursor can use the local MCP server (`rustyard mcp`) to search and install apps with your approval. claude.ai, ChatGPT and other web agents can use the read-only remote MCP server at `https://api.rustyard.store/mcp`. Scripts can use the REST API or the JSON data files. See [MCP server for AI agents](#mcp-server-for-ai-agents).

</details>

<details>
<summary><b>Does Rustyard collect any data?</b></summary>

No. There is no account, no telemetry and no background service. Rustyard fetches the registry index, checks for new versions, and downloads the files you choose to install. The API at api.rustyard.store does not log queries.

</details>

<details>
<summary><b>How do I get my app listed?</b></summary>

Add a TOML manifest to `registry/apps` and open a pull request. [CONTRIBUTING.md](CONTRIBUTING.md#add-an-application) has the steps and rules. Every app page on rustyard.store links to your repository with a ★ Star on GitHub button. [Why list your app](CONTRIBUTING.md#why-list-your-app).

</details>

## Contributing

Rustyard grows through the people who add apps to it. If you have built something in Rust, or use a Rust app you like, add it.

### Add an app

1. Create `registry/apps/<id>.toml`. Four lines are enough:

   ```toml
   name = "ripgrep"
   repository = "https://github.com/BurntSushi/ripgrep"
   alternatives_to = ["grep", "ag", "ack"]
   category = "terminal"
   ```

2. Open a pull request. CI checks the repository and prints the file Rustyard will install on each platform.
3. Unless the repository has 1,000+ stars, or 100+ stars and is six months old, scan those files on [VirusTotal](https://www.virustotal.com) and link the reports in the pull request.

A maintainer reviews it, and once it is merged the app is on rustyard.store and in the app. New releases reach people as soon as you publish them. Apps from smaller or younger repositories are labelled **New project** ([which ones](CONTRIBUTING.md#established-repositories)), and Rustyard tells people so before they install one.

Don't want to write the file? [Suggest the app](https://github.com/rustyardorg/rustyard/issues/new?template=app-suggestion.yml) in an issue. All the rules are in [CONTRIBUTING.md](CONTRIBUTING.md#add-an-application).

### Work on Rustyard

- [Build, test and release](CONTRIBUTING.md#work-on-rustyard-itself)
- [How Rustyard works](docs/HOW-IT-WORKS.md): registry, install methods, Replace and Oxidize, where files go, known limitations
- [Performance targets](docs/PERFORMANCE.md) · [Packaging](packaging/README.md) · [API and Worker](worker/README.md) · [Code of conduct](CODE_OF_CONDUCT.md)

<details>
<summary>Repository layout</summary>

| Path | Contents |
|---|---|
| `crates/core` | Registry, search, asset resolution and the install engine. Shared by the CLI, the app, the API and the site. |
| `crates/rustyard` | The `rustyard` CLI, desktop app (iced) and local MCP server |
| `crates/api` | Everything api.rustyard.store answers: REST endpoints and the remote MCP server |
| `crates/site-search` | The search on rustyard.store, compiled to WebAssembly |
| `crates/xtask` | Project tasks: `cargo xtask set-version`, `cargo xtask e2e` |
| `worker` | The Cloudflare Worker shell around `crates/api` |
| `registry` | App manifests, the programs they replace, and pulled releases |
| `site` | rustyard.store styles, scripts and the OpenAPI file |
| `packaging` | AUR package and the `.deb` and `.rpm` builds ([all channels](packaging/README.md)) |

</details>

## Team

Rustyard is a team effort by Einar Holt ([LinkedIn](https://www.linkedin.com/in/einarholt), [GitHub](https://github.com/byggmesterPRO)), Mikkel Skretteberg ([LinkedIn](https://www.linkedin.com/in/mikkelskretteberg/), [GitHub](https://github.com/mskre)) and Oscar Westbye ([LinkedIn](https://www.linkedin.com/in/oscar-gangstad-westbye-3b2831250/), [GitHub](https://github.com/Oscar-west)), AI engineers at [Wybe Robotics](https://wybe.me). We started the project together in December 2026. [More about us](https://rustyard.store/about/).

If Rustyard is useful to you, a ⭐ on GitHub helps other people find it.

## License

MIT. See [LICENSE](LICENSE).

The Rust logo in `crates/rustyard/assets/` is © the Rust Foundation, from [rust-lang/rust-artwork](https://github.com/rust-lang/rust-artwork), under [CC-BY 4.0](https://creativecommons.org/licenses/by/4.0/). Rustyard converts it and fills it with its orange accent to show it as the "R" of "Rust". Rustyard is an independent project, not affiliated with or endorsed by the Rust Foundation. See the [Rust trademark policy](https://rustfoundation.org/policy/rust-trademark-policy/).

## Star history

<a href="https://www.star-history.com/?repos=rustyardorg%2Frustyard&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=rustyardorg/rustyard&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=rustyardorg/rustyard&type=date&legend=top-left" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=rustyardorg/rustyard&type=date&legend=top-left" />
 </picture>
</a>
