# Install and update Rustyard

The quick commands for each system are in the [README](../README.md#install). This page covers the rest: which file to download, notes for Windows, macOS and NixOS, building from source, letting an AI assistant install it, and updates.

- [Download](#download)
- [Command line only](#command-line-only)
- [From source](#from-source)
- [Windows, macOS and NixOS](#windows-macos-and-nixos)
- [Let an AI assistant install it](#let-an-ai-assistant-install-it)
- [Updates](#updates)

## Download

No package manager? Download Rustyard from [rustyard.store](https://rustyard.store/get/). On macOS and Linux, unpack it and run it.

On Windows the download is the Rustyard setup: open it and choose Install. It installs Rustyard as the [script](#windows) does, and Open Rustyard then starts it. If SmartScreen warns you, choose More info, then Run anyway. `rustyard-...-setup.exe --silent` installs with no questions, for scripts. The zip is the portable option: run `rustyard` from it to try Rustyard without installing.

Or take the file for your system from the [latest release](https://github.com/rustyardorg/rustyard/releases/latest):

| System | x64 | ARM64 |
|---|---|---|
| Windows setup | `rustyard-v<version>-x86_64-pc-windows-msvc-setup.exe` | `rustyard-v<version>-aarch64-pc-windows-msvc-setup.exe` |
| Windows portable | `rustyard-v<version>-x86_64-pc-windows-msvc.zip` | `rustyard-v<version>-aarch64-pc-windows-msvc.zip` |
| macOS | `Rustyard-v<version>-macos-universal.zip` | same file |
| Linux | `rustyard-v<version>-x86_64-unknown-linux-gnu.tar.gz` | `rustyard-v<version>-aarch64-unknown-linux-gnu.tar.gz` |
| Debian, Ubuntu | `rustyard_<version>-1_amd64.deb` | `rustyard_<version>-1_arm64.deb` |
| Fedora, openSUSE | `rustyard-<version>-1.x86_64.rpm` | `rustyard-<version>-1.aarch64.rpm` |

Install a `.deb` with `sudo apt install ./rustyard_*.deb` and an `.rpm` with `sudo dnf install ./rustyard-*.rpm`. On openSUSE: `sudo zypper install --allow-unsigned-rpm ./rustyard-*.rpm`.

Linux needs glibc 2.35 or later and X11 or Wayland. Every file has a `.sha256` next to it, and `gh attestation verify <file> --repo rustyardorg/rustyard` checks where it was built. The `.deb` and `.rpm` are not signed with a package key, and there is no APT or DNF repository yet.

## Command line only

The `rustyard` command without the window, for terminals, servers and containers: the same commands as the app, built without the GPU and display libraries. On macOS and Linux, x86-64 and ARM64:

```bash
curl -fsSL https://rustyard.store/install.sh | sh
```

[The script](../site/install.sh) downloads `rustyard-cli-v<version>-<target>.tar.gz` from the latest release, checks its SHA-256 and that it starts, puts `rustyard` in `~/.local/bin` (next to the programs Rustyard installs) and runs `rustyard path --add` if that folder is not on PATH. `RUSTYARD_VERSION=v1.2.3` picks a release and `RUSTYARD_NO_MODIFY_PATH=1` leaves your shell profiles alone. To remove it, delete `~/.local/bin/rustyard`. On Linux it is a static build, so it runs on any distribution, including Alpine, RHEL and Rocky 8 or 9, Amazon Linux and older Debian and Ubuntu. It needs the system's CA certificates (the `ca-certificates` package) to download anything.

With Homebrew, on macOS or Linux:

```bash
brew install rustyardorg/tap/rustyard-cli
```

The app and the Homebrew cask already include the same command, so install one or the other.

## From source

Rust 1.89 or later:

```bash
cargo install --git https://github.com/rustyardorg/rustyard --locked rustyard
```

On Linux, install `libxkbcommon-dev` and `libwayland-dev` first, or add `--no-default-features` to build the command line only.

## Windows, macOS and NixOS

### Windows

`irm https://rustyard.store/install.ps1 | iex` in PowerShell runs [a script](../site/install.ps1) that downloads the newest Rustyard setup for this PC, checks its SHA-256 and runs it with `--silent`: Rustyard goes to `%LOCALAPPDATA%\Programs\Rustyard`, the Start menu, Installed apps and your PATH, with no administrator rights. `rustyard self uninstall` or Installed apps removes it.

With [Scoop](https://scoop.sh): `scoop bucket add rustyard https://github.com/rustyardorg/scoop-bucket`, then `scoop install rustyard/rustyard`. Scoop puts Rustyard in `scoop\apps\rustyard` and in the Start menu under Scoop Apps, and `scoop update rustyard` updates it. The [bucket](https://github.com/rustyardorg/scoop-bucket) checks for a new release every four hours.

### macOS

Since 0.8.1 the app is signed with a Developer ID and notarized by Apple, so it opens like any other app, from Homebrew or from the downloaded zip.

### NixOS

Add `inputs.rustyard.url = "github:rustyardorg/rustyard";` to your flake and `inputs.rustyard.packages.${pkgs.stdenv.hostPlatform.system}.default` to `environment.systemPackages`. Most applications Rustyard installs are built for other Linux systems and need [`programs.nix-ld.enable = true;`](https://github.com/nix-community/nix-ld) to run.

## Let an AI assistant install it

Paste this into an assistant that can run commands on your computer, such as Claude Code or another coding agent:

```text
Install Rustyard (https://github.com/rustyardorg/rustyard) on this computer.
1. Find the operating system, its version and the CPU (x64 or ARM64).
2. Use the first method that fits:
   - Windows 10 or 11, in PowerShell: irm https://rustyard.store/install.ps1 | iex
     (or with Scoop: scoop bucket add rustyard https://github.com/rustyardorg/scoop-bucket,
     then scoop install rustyard/rustyard; or winget install Rustyard.Rustyard once WinGet lists it)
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

## Updates

Rustyard tells you when a new version is out. A copy you downloaded for Windows or Linux, or one from `install.sh`, [updates itself](HOW-IT-WORKS.md#updates). On macOS, download the new `Rustyard.app` and put it in place of the old one. A copy from the Homebrew cask updates with one click: Rustyard runs `brew upgrade --cask rustyardorg/tap/rustyard` for you and shows its progress.

The `rustyard-cli` formula updates with `brew upgrade rustyardorg/tap/rustyard-cli`. Other package managers update there, and the Updates page gives the command to copy: `scoop update rustyard`, `winget upgrade --exact --id Rustyard.Rustyard`, `yay -Syu`, `nix profile upgrade rustyard`, or the new `.deb` or `.rpm`.
