# Packaging

Where Rustyard is published, how each channel gets a new version, and what a maintainer sets up once. The Release workflow (`.github/workflows/release.yml`) builds and publishes every release.

| Channel | Files | How a release gets there | One-time setup |
|---|---|---|---|
| GitHub Releases: zip, tar.gz, Windows setup, macOS app | `cargo xtask macos-app` ([`crates/xtask/src/macos_app.rs`](../crates/xtask/src/macos_app.rs)) | `build` job; `macos-app` joins, signs and uploads the universal app; `windows` (`.github/workflows/windows.yml`) builds, signs and packages the Windows files | see [Windows signing](#windows-signing) |
| `.deb` and `.rpm` | `packaging/nfpm.yaml`, `packaging/linux/` | `build` job, Linux legs: `cargo xtask packages` | none |
| Homebrew cask | [rustyardorg/homebrew-tap](https://github.com/rustyardorg/homebrew-tap) | `publish` job starts the tap's `update-cask.yml` | `HOMEBREW_TAP_TOKEN` secret (done) |
| Scoop bucket | [rustyardorg/scoop-bucket](https://github.com/rustyardorg/scoop-bucket) | the bucket's Excavator workflow checks for a new release every four hours and updates the manifest from the release's Windows zips and their `.sha256` files; its Install workflow then installs it on Windows and runs `rustyard --version` | none |
| AUR `rustyard-bin` | `packaging/aur/PKGBUILD` | `aur` job | see [AUR](#aur) |
| WinGet `Rustyard.Rustyard` | none in this repo; the manifests live in microsoft/winget-pkgs | `winget` job | see [WinGet](#winget) |
| Nix flake | `flake.nix`, `flake.lock`, `nix/package.nix` | nothing: users build from the repo | none |
| Windows install script | `site/install.ps1`, served at `https://rustyard.store/install.ps1` | nothing: it downloads `releases/latest/download/rustyard-<target>-setup.exe` and its `.sha256`, so it needs those names to stay as they are | none |

The `aur` and `winget` jobs skip themselves until their secrets exist, and run after the release is public. When one fails, the release itself is already out; rerun the job.

Every installed copy finds out about a new version from the registry index. A copy that a package manager installed does not replace itself: `managed_elsewhere` in `crates/core/src/self_update.rs` recognizes Homebrew, Cargo, WinGet, Scoop (any folder laid out as `apps\rustyard\<version>`, so a custom Scoop root too), Nix and `/usr/bin` (the `.deb`, `.rpm` and AUR packages). For the Homebrew cask Rustyard runs `brew upgrade --cask rustyardorg/tap/rustyard` itself and checks the new version; for the others it shows the command to copy, or what to do. A new channel that installs somewhere else needs a line there. The copy that `rustyard self install` puts in `%LOCALAPPDATA%\Programs\Rustyard` is not managed elsewhere: it updates itself in place, and `rustyard self uninstall` removes it.

## Windows setup

Each Windows release has three files per CPU: the portable zip, `rustyard-<tag>-<target>-setup.exe` and a version-less copy of it, `rustyard-<target>-setup.exe`, so `releases/latest/download/rustyard-<target>-setup.exe` always gives the newest setup. The setup is `rustyard.exe` itself under another name: started with no arguments under a file name that contains `setup`, it opens a small window with Install and Cancel, runs `rustyard self install` and offers to open the installed copy. `--silent` installs with no questions and opens nothing, for scripts. The website's Windows button gives the setup and links the zip as the portable option. The install script downloads the version-less setup, checks its `.sha256` and runs it with `--silent`. WinGet and the self-updater keep using the zip. Uninstall from Settings, Apps, or with `rustyard self uninstall`.

## Windows signing

[SignPath Foundation](https://signpath.org) signs `rustyard.exe` for free, with [SignPath.io](https://about.signpath.io). `.github/workflows/windows.yml` builds it on GitHub-hosted runners for both CPUs, uploads both copies as one workflow artifact and sends one signing request to SignPath. One of the approvers approves the request by hand in SignPath. The job then checks each signature, product name and version, and makes the zip, both setup files, their checksums and attestations from the signed file. One request covers both CPUs, so each release needs one approval.

Set up once in the repository's settings (Secrets and variables, Actions):

- Secret `SIGNPATH_API_TOKEN`: the API token of a SignPath user who may submit signing requests to the project.
- Variables `SIGNPATH_ORGANIZATION_ID` and `SIGNPATH_PROJECT_SLUG`, from SignPath.
- Variable `SIGNPATH_SIGNING_POLICY`: the policy releases are signed with, `release-signing` once SignPath Foundation has issued the certificate. Windows does not trust the test certificate, so a release signed with `test-signing` fails its signature check and is not published.

While `SIGNPATH_SIGNING_POLICY` is unset, releases ship unsigned Windows files, as before signing, with a warning in the run and its summary. Once it is set, a missing secret or variable stops the release instead.

In SignPath the project uses the GitHub.com trusted build system and this artifact configuration:

```xml
<artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
  <parameters>
    <parameter name="version" required="true" />
  </parameters>
  <zip-file>
    <pe-file-set product-name="Rustyard" product-version="${version}">
      <include path="windows-x86_64-pc-windows-msvc/rustyard.exe" />
      <include path="windows-aarch64-pc-windows-msvc/rustyard.exe" />
      <for-each>
        <authenticode-sign />
      </for-each>
    </pe-file-set>
  </zip-file>
</artifact-configuration>
```

`version` is the package version in `Cargo.toml`, which `crates/rustyard/build.rs` writes into the program as its product version.

To test the setup, run the Windows workflow by hand (Actions, Windows, Run workflow). It signs the chosen branch with the `test-signing` policy and SignPath's test certificate, checks the signatures and keeps the signed files for seven days as the run's `windows-signed` artifact. It publishes nothing. Windows does not trust the test certificate, so the check shows a status other than `Valid`.

While a request waits for approval, the release stays a draft and the Windows job waits, for up to 5 hours. Later releases do not wait for it: only the step that picks the version number runs one at a time. A request that is refused or not approved within 5 hours fails the job and the release stays a draft, never published with unsigned Windows files. Rerun the run's failed jobs to send a new request. A release published after a newer one is not marked latest, and Homebrew, the AUR, WinGet and the MCP Registry keep the newer version.

## Linux packages

`cargo xtask packages <tag> <target> <program> <out dir>` ([`crates/xtask/src/packages.rs`](../crates/xtask/src/packages.rs)) stages the program and a changelog in `target/nfpm/` and runs nFPM for both formats. It uses `nfpm` from PATH, or downloads the pinned version and checks its SHA-256. On a system other than Linux, install nFPM first. To change nFPM's version, change `NFPM_VERSION` and both checksums together.

The program links only glibc 2.35+ and libgcc. The window libraries (xkbcommon, Wayland, X11, Vulkan, EGL) are loaded at runtime, so `nfpm.yaml` lists them by hand: the command line runs without them, so they are recommendations. The rpm names libraries (`libX11.so.6()(64bit)`), not packages, so one file works on Fedora and openSUSE.

CI builds the `.deb` on every pull request, installs it and checks that it runs.

The desktop entry, `linux/io.github.rustyardorg.rustyard.desktop`, is named after the window's application id (`APP_ID` in `crates/rustyard/src/gui/chrome.rs`), which is how desktops match the window to its icon. Change both together. The `.deb`, `.rpm`, AUR and Nix packages all install it.

## AUR

1. Create an account at [aur.archlinux.org](https://aur.archlinux.org/register) and add an SSH public key to it. Use a key made for this only: `ssh-keygen -t ed25519 -f aur -C rustyard-aur`.
2. Add three secrets to this repository: `AUR_SSH_PRIVATE_KEY` (the private key), `AUR_USERNAME` and `AUR_EMAIL` (name and email for the AUR commits).

The next release creates `rustyard-bin` with its first push. The job sets `pkgver`, fills in the checksums with `updpkgsums`, builds the package to check it, and pushes `PKGBUILD` and `.SRCINFO`. To publish a fix without a new release (a new `pkgrel`), run the same steps by hand from an Arch machine.

## Scoop

The bucket uses the portable zip, so the zip name, its top folder `rustyard-<tag>-<target>` and the `.zip.sha256` file must stay as they are. Scoop makes its own Start menu entry, under Scoop Apps, and Rustyard does not offer another one. Scoop will not update a program that is running, so Rustyard tells a Scoop copy to close first and run `scoop update rustyard`.

## WinGet

WinGet takes a package once a moderator approves it, so the first version goes in by hand. After that, Komac in the `winget` job opens a pull request at microsoft/winget-pkgs for every release.

The pull requests come from [mskre/winget-pkgs](https://github.com/mskre/winget-pkgs), Mikkel Skretteberg's fork, not from the organization: Komac submits from the fork of the account that owns the token, and GitHub offers "Allow edits by maintainers" only on forks a person owns, so the winget-pkgs maintainers can push fixes to these pull requests only when they come from a personal fork. The first one is [microsoft/winget-pkgs#509885](https://github.com/microsoft/winget-pkgs/pull/509885).

1. Fork [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) with the account that will submit. Keep the name `winget-pkgs`.
2. Open the first pull request, for the newest release: `manifests/r/Rustyard/Rustyard/<version>/` with the version, installer and `en-US` locale manifests (schema 1.28.0). [Komac](https://github.com/russellbanks/Komac)'s `komac new Rustyard.Rustyard` writes them; check them with `winget validate` and `winget install --manifest` on Windows. Sign the Microsoft CLA when the bot asks. New packages wait weeks for review.
3. Once Rustyard.Rustyard is listed, add a classic personal access token from the fork's account, with the `public_repo` scope, as the `WINGET_TOKEN` secret. Fine-grained tokens do not work.

What the manifests say about the program:

- `InstallerType: zip`, `NestedInstallerType: portable`, `RelativeFilePath: rustyard-<tag>-<target>\rustyard.exe`, `PortableCommandAlias: rustyard`, one installer each for x64 and arm64. Komac finds the new path in each release's zip, as long as the zip holds one `.exe`.
- No dependencies: `.cargo/config.toml` links the C runtime into `rustyard.exe`, so it needs no Visual C++ Redistributable.

## Nix

`nix/package.nix` builds the `rustyard` package with `rustPlatform.buildRustPackage` from `Cargo.lock`, so a dependency update needs no hash. On Linux it adds the window libraries to the program's runpath, because nothing links them. `nix flake update` moves `flake.lock` to a newer nixpkgs; the Nix workflow builds the flake on Linux when the flake, `Cargo.lock` or `packaging/linux` change. Start it by hand (Actions, Nix, Run workflow) to also build it on Apple silicon.

Not in nixpkgs yet. nixpkgs asks that a package be used by others first; when Rustyard is, submit `pkgs/by-name/ru/rustyard/package.nix` with `fetchFromGitHub` and `cargoHash` in place of the local source and `cargoLock`.

## Not published, and why

- Flathub and Snap: their sandboxes stop Rustyard from installing to your home folder and running other package managers, which is what it does.
- An APT and DNF repository, so `apt upgrade` and `dnf upgrade` update Rustyard: needs a package signing key and a place to host it.
- cargo-binstall: the crates.io name `rustyard` belongs to another project.
