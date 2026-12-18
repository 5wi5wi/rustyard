# Contributing

## Why list your app

- People find it by the program they already use. Someone who types `vscode` or `grep` sees your app next to the one they want to leave.
- They install it with one click on Windows, macOS and Linux, from your own GitHub releases.
- Every app page, on [rustyard.store](https://rustyard.store) and in the desktop app, has a **★ Star on GitHub** button that opens your repository. People who installed your app also see a line asking them to star it.

Rustyard has no telemetry, so it doesn't count those clicks. You see them as stars on your repository.

## Add an application

1. Create `registry/apps/<id>.toml`. The file name is the application's id: lowercase letters, digits, `-`, `_`, `.`, starting with a letter or digit.
2. Write the minimum:

   ```toml
   name = "ripgrep"
   repository = "https://github.com/BurntSushi/ripgrep"
   alternatives_to = ["grep", "ag", "ack"]
   category = "terminal"
   ```

3. Check it locally (optional; CI does the same):

   ```
   cargo run -p rustyard-core --bin rustyard-registry -- validate registry
   GITHUB_TOKEN=... cargo run -p rustyard-core --bin rustyard-registry -- check registry <id>
   ```

   `check` validates the whole registry and then resolves only the applications you name. It prints, for every platform, which release asset will be installed. Read it: that is what users will get. (`build registry /tmp/index.json` does the same for every application and writes the index.)
4. Unless your repository is established (see below), scan every file that `check` prints on [VirusTotal](https://www.virustotal.com).
5. Open a pull request, with a link to each VirusTotal report in its description.

Everything else (description, license, stars, latest release, assets, checksums, supported platforms) is derived from GitHub.

### Acceptance rules

Rustyard lists open-source applications only. An app whose source is not public cannot be listed, however it is built: Rustyard checks the Rust from the repository's own code.

CI rejects a manifest when:

- it has unknown fields (there is deliberately no way to run scripts or commands);
- the repository has no license (Rustyard lists open-source applications only; a license GitHub does not recognise is checked by a reviewer);
- the repository does not exist, or Rust is less than 30% of its code, or Rust is not its largest or second largest language (see "Partly Rust" below);
- another manifest already lists the same repository or a name that differs only in case and punctuation;
- release-asset matching is ambiguous on any platform;
- no platform has any installation method.

### Established repositories

A repository with at least 100 stars that GitHub created at least 6 months ago is established. Enough people use it to notice a bad release, so:

- its new releases are offered as soon as they are published, with no three-day wait (see "Releases");
- its first submission needs no VirusTotal reports;
- it is not labelled a new project.

`check` prints `established` for one.

### VirusTotal scan

An application's first submission, as a pull request or as an issue suggesting it, must link a [VirusTotal](https://www.virustotal.com) report for every file Rustyard would download: each release asset that `check` prints, and each fixed `url`. Upload the files yourself and paste the report links (`https://www.virustotal.com/gui/file/<sha256>`). A platform installed only through a package manager needs no report.

Rustyard installs in one click, so people do not get the warnings they would see when downloading by hand. We do not list an application whose file Microsoft Defender flags, even when it is likely a false positive, until it is cleared or signed. Other detections are reviewed case by case; say in the pull request if you know why an engine flags your file.

A submission without the reports is not reviewed until they are added.

### New projects

The reports cover the release you submit, not the ones after it, and the registry does not scan later releases. So an application whose repository is not established is labelled **New project** in Rustyard, the CLI's JSON and on rustyard.store. Before it installs one, Rustyard shows its stars, how long it has been on GitHub, who publishes it, whether GitHub has a build attestation for the exact file (it was built by GitHub Actions in your repository), and a link to the file on VirusTotal. The label goes once the repository is established.

To show that your files come from your own CI, attest them in your release workflow with [`actions/attest-build-provenance`](https://github.com/actions/attest-build-provenance).

### Releases

Rustyard offers a new release only once it has been out for three days, unless your repository is established. Until then it offers your previous stable release, and it looks for that release among your 20 newest releases on GitHub, pre-releases included. If more than 19 pre-releases sit above your latest stable release, Rustyard cannot find the previous one and offers the new release as soon as it is published, with no wait.

So keep your stable releases within your 20 newest. If you publish a nightly on every push, publish it as one rolling pre-release whose files you replace, or delete old nightlies so fewer than 20 sit above your latest stable release. `check` shows which release Rustyard offers: if it prints `no older release qualifies` while you have older stable releases, they are out of reach.

### Describing alternatives honestly

`alternatives_to` entries refer to ids in [`registry/incumbents.toml`](registry/incumbents.toml) (add an incumbent there if needed, with the executable names, and for windowed programs the app menu names, that reveal it is installed). Plain strings mean a direct replacement. Use the detailed form whenever the replacement is partial, and say what differs:

```toml
alternatives_to = [
  "httpie",
  { name = "curl", relation = "partial", notes = "Covers HTTP requests; curl supports many more protocols." },
]
```

Do not claim an application is better because it is written in Rust. Notes should help someone decide, including when they should keep what they have.

An unofficial client of someone else's service (one that uses its API or web endpoints without its approval) must set `unofficial` to the service's name. Rustyard, the CLI and rustyard.store then label it "Unofficial", say it is not made or approved by that service, and find it under a search for "unofficial". Say in its notes what users risk, such as an account being restricted.

### Partly Rust

When Rust is the repository's second largest language, not its largest, the application is listed as "Partly Rust". This is read from GitHub's language numbers when the registry is built; a manifest cannot set it. Rustyard, the CLI and rustyard.store label it, and its page says how much of the code is Rust. Oxidize does not suggest it as a replacement: it only names it under "Also partly written in Rust", so people know it exists. On rustyard.store it is listed in its own section on the alternatives pages, and a search for "partial" or "partly" finds it.

Libraries and frameworks are listed with `kind = "library"` or `kind = "framework"`. They appear in search but are never installed.

### Optional fields

```toml
id = "jj"                    # when it should differ from the file name
description = "..."          # overrides the GitHub description
icon = "https://raw.githubusercontent.com/<owner>/<repo>/HEAD/logo.png"
                             # square PNG/JPEG logo; organisation-owned repos get
                             # their avatar automatically, so only personal repos need it
binaries = ["rg"]            # programs to put on PATH (detected when omitted)
gui = true                   # a windowed app: Open starts it directly
kind = "application"         # or "library", "framework"
unofficial = "Instagram"     # an unofficial client of this service (see below)

[packages]                   # for users who chose a package manager, or when no direct download fits
homebrew = "ripgrep"
homebrew-cask = "zed"
winget = "BurntSushi.ripgrep.MSVC"
scoop = "ripgrep"
flatpak = "org.wezfurlong.wezterm"
apt = "ripgrep"
dnf = "ripgrep"
pacman = "ripgrep"
cargo = "ripgrep"            # crate name; without it, Cargo is never used
cargo-binstall = "ripgrep"
```

Only list a package after looking it up in that manager's own source (the winget-pkgs repository, formulae.brew.sh, Scoop's main bucket, Flathub, your distribution's package site, crates.io) and seeing that it points to the application's repository or website. The same name is not enough: `rage` on Arch Linux is a video player, not the encryption tool. The app and the website show these managers for each application.

### Unusual distribution: platform overrides

Add `[install.windows]`, `[install.macos]` or `[install.linux]`:

| `type` | Meaning |
|---|---|
| `github-release` | Pick from the latest release (with `asset_pattern` to narrow it) |
| `zip`, `tar.gz`, `tar.xz`, `binary`, `appimage`, `dmg`, `pkg`, `msi`, `exe`, `deb`, `rpm` | Same, but the asset must be this format. `exe` means a setup program. |
| `url` (or any format above with `url`) | Download a fixed HTTPS URL. Add `sha256` to pin it. |
| `homebrew`, `homebrew-cask`, `winget`, `scoop`, `flatpak`, `apt`, `dnf`, `pacman`, `cargo`, `cargo-binstall` | Use that package manager, with `package` |

`asset_pattern` is a case-insensitive wildcard (`*`, `?`). When the matched assets do not name their architecture, say which they are built for with `arches = ["x86_64"]` (or `"aarch64"`); otherwise the pattern is trusted for every architecture of that OS, which is right for universal macOS builds. When the latest release has no file that matches, Rustyard tries the app's package managers, as it does without an override; a pattern that matches more than one file is an error to fix here.

```toml
[install.windows]
type = "binary"
asset_pattern = "Alacritty-*-portable.exe"
arches = ["x86_64"]

[install.macos]
type = "homebrew"
package = "gitui"
```

## Pull a release or an application (maintainers)

[`registry/security.toml`](registry/security.toml) records decisions about releases. It is reviewed like any other change, and a merge publishes a new index within minutes.

```toml
[[block]]                    # never offer this
app = "example"
versions = ["v1.4.0"]        # leave out versions and sha256 to pull the whole application
sha256 = ["<64 hex digits>"] # optional: an exact download, if a file was swapped under a version
reason = "v1.4.0 was uploaded from a compromised account."   # shown to people who have it
date = "2026-12-17"

[[allow]]                    # offer a release before its three days are up, e.g. an urgent fix
app = "example"
version = "v1.4.1"

[[accept]]                   # a repository move or re-creation you have checked
app = "example"
repo_id = 123456789          # and/or owner_id, as the alert issue gives them
```

When the daily build holds an application, the Registry workflow opens an issue titled `Registry alert: <id>` with the `registry-alert` label. Check what changed upstream, then add an `[[accept]]` to follow it, or a `[[block]]` if it looks wrong. Close the issue once it is resolved.

## Work on Rustyard itself

- `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` must pass; CI runs them on Windows, macOS and Linux.
- Keep it small. A new dependency, module or abstraction needs a reason that a reviewer can check: say it in the pull request.
- Discovery and installation are deterministic rules. No AI or remote services decide what gets installed.
- Prefer teaching the asset matcher a general naming convention (with a test in `crates/core/src/assets.rs`) over per-application code. Adding an application should never need a change to Rust code.
- Report outcomes honestly in the UI: if Rustyard cannot verify, automate or undo something, it says so.

### Build

```
cargo build --release                               # GUI + CLI
cargo build --release -p rustyard --no-default-features   # CLI only
cargo test --workspace
```

Linux needs `libxkbcommon-dev` and `libwayland-dev` to build the GUI.

To build the macOS app bundle (universal, zipped):

```
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release -p rustyard --target aarch64-apple-darwin
cargo build --release -p rustyard --target x86_64-apple-darwin
cargo xtask macos-app v0.3.1 target/aarch64-apple-darwin/release/rustyard target/x86_64-apple-darwin/release/rustyard dist
```

The bundle is ad-hoc signed unless `MACOS_SIGN_IDENTITY` names a Developer ID Application identity in your keychain. With it, the task also notarizes and staples the app when it has credentials: `NOTARY_PROFILE` (saved with `xcrun notarytool store-credentials`), or an App Store Connect API key in `NOTARY_KEY_PATH`, `NOTARY_KEY_ID` and `NOTARY_ISSUER_ID`. The Release workflow takes these from the `MACOS_CERTIFICATE_P12` (base64), `MACOS_CERTIFICATE_PASSWORD`, `APPLE_API_KEY_P8`, `APPLE_API_KEY_ID` and `APPLE_API_ISSUER_ID` secrets, and ad-hoc signs when they are missing.

The workspace has five crates: `rustyard-core` (registry, search, asset resolution, installation engine, and the `rustyard-registry` CI tool), `rustyard` (CLI and iced GUI), `rustyard-api` (what api.rustyard.store answers; `worker/` runs it on Cloudflare Workers), `rustyard-site-search` (the search on rustyard.store's front page: core's search compiled to WebAssembly; `cargo xtask site-search` builds it for `rustyard-site`) and `xtask`, the project's own tasks: `cargo xtask set-version <version>`, which semantic-release runs for each release, `cargo xtask packages`, which builds the `.deb` and `.rpm` packages ([packaging/README.md](packaging/README.md#linux-packages)), and `cargo xtask e2e <path-to-rustyard>`, which installs, updates and removes real applications with a built Rustyard (set `RUSTYARD_HOME` to keep it away from your own installs). The GUI draws with the GPU (wgpu) so scrolling stays smooth, and falls back to iced's software renderer (tiny-skia) where no GPU is available. The GPU path costs about 200 MB of mostly driver memory; see [docs/PERFORMANCE.md](docs/PERFORMANCE.md).

Dependencies and why each is here: `iced` (native UI), `reqwest` with rustls (HTTPS), `serde`/`serde_json`/`toml` (index, manifests, receipts), `clap` (CLI), `sha2` (checksums), `zip`, `tar`, `flate2`, `lzma-rust2` (archives, pure Rust), `dirs` (platform directories), `image` (logos, PNG and JPEG only), `windows` (Start menu shortcuts, Windows only). Tokio is not a direct dependency; background work in the GUI runs on short-lived threads.

### Public records

`crates/core/src/api.rs` defines the JSON that `--json`, `rustyard mcp`, rustyard.store/api/v1 and the Worker return. Other people's programs read it. Within `api::SCHEMA` you may add fields, never rename or remove one; update `site/openapi.json` in the same change. The Worker on api.rustyard.store compiles `crates/core` to WebAssembly through `crates/api`, so core must keep building with `--no-default-features --target wasm32-unknown-unknown` (no network client, no processes): the Worker workflow checks it.

## Releases

Releases are automatic. Every merge to `main` runs semantic-release, which reads the commit messages since the last tag. Pull requests are squash-merged, so write the pull request title as a [Conventional Commit](https://www.conventionalcommits.org):

| Title | Release |
| --- | --- |
| `feat: …`, `feat(gui): …` | minor (0.3.5 → 0.4.0) |
| `fix: …`, `perf: …`, `feat(registry): …` | patch (0.3.5 → 0.3.6) |
| `BREAKING CHANGE:` in the body | major |
| `docs`, `ci`, `chore`, `refactor`, `test`, anything with the `site` scope, or a title that is not a Conventional Commit | none |

The release commits the new version to `Cargo.toml` and `Cargo.lock`, tags it, and builds, signs and publishes the binaries. Do not change the version by hand.

Each release also attaches the `.deb` and `.rpm` packages, updates the Homebrew cask, publishes `rustyard-bin` to the AUR and submits the new version to WinGet. [`packaging/README.md`](packaging/README.md) lists every channel and what each needs.
