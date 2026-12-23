# The registry

The registry is the database behind Rustyard: every listed application, the programs each one replaces, and how to install it on each platform. It is open data, maintained in this repository through pull requests.

```
registry/apps/*.toml ──▶ Registry workflow ──▶ index.json ──▶ Rustyard app and CLI
  one file per app        validates, resolves    attested       rustyard.store/api/v1/*.json
                          releases and assets                   api.rustyard.store
```

## Manifests

Each application is a short TOML manifest in [`registry/apps`](../registry/apps):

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

The first four lines are all most apps need: description, license, releases and download files come from GitHub. Every field is described in the [manifest reference](../CONTRIBUTING.md#manifest-reference), and [Add an app](../CONTRIBUTING.md#add-an-app) walks through a pull request.

## What CI checks

Manifests are data only: unknown fields are rejected and there is no field for scripts or commands. For every app, CI checks that:

- the repository exists and is open source,
- Rust is its largest or second-largest language,
- each of the six target platforms resolves to exactly one file in the newest release.

When a new app is submitted from a smaller or younger repository, CI scans every file Rustyard would download on VirusTotal. Such apps are labelled New project, with what is known about the file shown before installing.

The result is one compact `index.json` with a GitHub build-provenance attestation. See [What CI rejects](../CONTRIBUTING.md#what-ci-rejects) and, for what happens after an app is accepted, the [security model](HOW-IT-WORKS.md#security).

## Another store

`rustyard-registry` can build the registry of another store, for apps written in another language. A `store.toml` in that registry says which store it is and how to measure its language:

```toml
id = "other-store"
name = "Other Store"
site = "https://store.example.org"
repository = "https://github.com/example/store"

[language]
name = "Rattle"
github = ["Rust"]             # GitHub's names for languages that count as it
extensions = ["rt"]           # source files GitHub's statistics leave out
confirmed_in = "rattle.toml"  # only apps with a table in this file are listed
```

With `confirmed_in`, a maintainer decides what is written in the language, and the 30% minimum does not apply. An app where another language is larger is still marked as partly written in it. Rustyard's own registry has no `store.toml`. The website generator does not read the file yet.

## Reading the registry

The index and per-app records are published as [JSON data files](API.md#data-files) and through the [REST API](API.md#rest-api) and [MCP server](MCP.md).
