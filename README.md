<p align="center">
  <a href="https://rustyard.store"><picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/hero.png">
    <img src="docs/assets/hero.gif" width="800" alt="Containers labelled VS Code, grep and TeamViewer flip to Zed, ripgrep and RustDesk, then come together as the Rustyard logo. There's a Rust alternative for that.">
  </picture></a>
</p>

<h1 align="center">Rustyard</h1>

<p align="center"><b>A free app store for apps written in Rust.</b><br>
Type an app you use. See the Rust alternatives and what they can't do yet. Click Install.</p>

<p align="center">
<a href="https://rustyard.store/get/"><b>Download for Windows, Mac or Linux</b></a> ·
<a href="https://rustyard.store">Browse the apps</a> ·
<a href="CONTRIBUTING.md">Add an app</a>
</p>

<p align="center">
<a href="https://github.com/rustyardorg/rustyard/releases"><img src="https://img.shields.io/github/v/release/rustyardorg/rustyard?style=flat&colorA=111111&colorB=2ea44f&label=release" alt="Latest release"></a>
<a href="https://github.com/rustyardorg/rustyard/stargazers"><img src="https://img.shields.io/github/stars/rustyardorg/rustyard?style=flat&colorA=111111&colorB=dfb317&label=stars" alt="GitHub stars"></a>
<a href="registry/apps"><img src="https://img.shields.io/badge/apps-183-111111?style=flat&colorA=111111&colorB=2ea44f" alt="Applications in the registry"></a>
<a href="#license"><img src="https://img.shields.io/badge/license-MIT-111111?style=flat&colorA=111111&colorB=007ec6" alt="MIT license"></a>
</p>

<p align="center">Like the idea? A ⭐ at the top of this page saves Rustyard to your list and tells us it helped.</p>

- One native program for Windows, macOS and Linux. No Electron, no browser engine.
- No account, no telemetry, no background service. Works offline.
- Installs into your user account. Checks each download against its checksum and tells you when there is none.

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

### Updates

Rustyard tells you when a new version is out. A downloaded copy [updates itself](docs/HOW-IT-WORKS.md#updates). A copy from the Homebrew cask updates with one click: Rustyard runs `brew upgrade --cask rustyardorg/tap/rustyard` for you and shows its progress as it goes. Other package managers update there, and the Updates page gives the command to copy: `winget upgrade --exact --id Rustyard.Rustyard`, `yay -Syu`, `nix profile upgrade rustyard`, or the new `.deb` or `.rpm`.

### Let an AI assistant install it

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

## Use

Run `rustyard` to open the app. The same things work in a terminal:

```
rustyard search vscode     # Rust alternatives to a program
rustyard install zed
rustyard update --all
rustyard oxidize           # programs on this computer that a Rust app can replace
rustyard replace eza       # `ls` opens eza; `rustyard restore eza` undoes it
rustyard uninstall zed
```

`rustyard --help` lists the rest. Add `--json` to `search`, `info` or `list` for output that scripts and agents can read.

## Use with AI agents

Claude Code, Codex, Cursor and other agents can search Rustyard and install apps through it.

**On your computer.** Rustyard has an MCP server built in. It can search, show details, list what Rustyard installed, scan for programs with a Rust alternative, and install, update or uninstall apps. Each change needs your approval. It refuses downloads without a checksum, system installers, anything that needs administrator rights and package managers other than Homebrew, and gives the command to run yourself instead.

```bash
claude mcp add rustyard -- rustyard mcp
```

For Codex, add this to `~/.codex/config.toml`:

```toml
[mcp_servers.rustyard]
command = "rustyard"
args = ["mcp"]
```

**On the web.** `https://api.rustyard.store/mcp` is a read-only MCP server for agents that cannot run programs, such as claude.ai and ChatGPT. The same host has a search API (`/v1/search?q=postman`), and [rustyard.store/api/v1](https://rustyard.store/agents/) has the whole registry as JSON. No key, and queries are not logged. See [rustyard.store/agents](https://rustyard.store/agents/).

## Rewrite your own app in Rust

No Rust alternative for a program you use? You can write one. [Rust Anything](https://github.com/erkamyaman/rust-anything) by [Erkam Yaman](https://github.com/erkamyaman) records what a program does, replays the same inputs against your Rust port and shows where the two differ. It works on TypeScript, JavaScript, Python, Go, C, Ruby, Java, Kotlin, PHP, C#, PowerShell and Swift, from one slow function up to a whole app. We use it for every Rust rewrite in this repository.

```bash
cargo install rust-anything
rust-anything analyze .     # which parts to move first
```

Start with its [README](https://github.com/erkamyaman/rust-anything#readme) and [porting guide](https://github.com/erkamyaman/rust-anything/blob/main/docs/porting-guide.md). It also ships a skill and an MCP server for Claude Code, Codex and other agents.

## Learn more

- [How Rustyard works](docs/HOW-IT-WORKS.md): the registry, install methods, security, Replace and Oxidize, where files go, known limitations
- [Add an application](CONTRIBUTING.md#add-an-application) or [work on Rustyard](CONTRIBUTING.md#work-on-rustyard-itself). Every app page has a ★ Star on GitHub button, so people who find your app here go straight to your repository to star it. [Why list your app](CONTRIBUTING.md#why-list-your-app)
- [Performance targets](docs/PERFORMANCE.md) · [Packaging](packaging/README.md) · [Report a vulnerability](SECURITY.md)

## Who makes Rustyard

Rustyard is a team effort by Einar Holt ([LinkedIn](https://www.linkedin.com/in/einarholt), [GitHub](https://github.com/byggmesterPRO)), Mikkel Skretteberg ([LinkedIn](https://www.linkedin.com/in/mikkelskretteberg/), [GitHub](https://github.com/mskre)) and Oscar Westbye ([LinkedIn](https://www.linkedin.com/in/oscar-gangstad-westbye-3b2831250/), [GitHub](https://github.com/Oscar-west)), AI engineers at [Wybe Robotics](https://wybe.me). Einar Holt started the project in December 2026. [More about us](https://rustyard.store/about/).

## License

MIT. See [LICENSE](LICENSE).

The Rust logo in `crates/rustyard/assets/` is © the Rust Foundation, from [rust-lang/rust-artwork](https://github.com/rust-lang/rust-artwork), under [CC-BY 4.0](https://creativecommons.org/licenses/by/4.0/). Rustyard converts it and fills it with its orange accent to show it as the "R" of "Rust". Rustyard is an independent project, not affiliated with or endorsed by the Rust Foundation. See the [Rust trademark policy](https://rustfoundation.org/policy/rust-trademark-policy/).

## Star History

<a href="https://www.star-history.com/?repos=rustyardorg%2Frustyard&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=rustyardorg/rustyard&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=rustyardorg/rustyard&type=date&legend=top-left" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=rustyardorg/rustyard&type=date&legend=top-left" />
 </picture>
</a>
