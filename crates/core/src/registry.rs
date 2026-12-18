//! The compact registry index: every manifest plus the repository and
//! release data CI gathered for it. Clients download this one file (with
//! `If-None-Match`, so an unchanged index costs one empty response) instead
//! of calling the GitHub API per application. A snapshot is compiled into
//! the binary, so Rustyard is browsable on first start without a network.

use crate::assets::Asset;
use crate::manifest::{Manifest, Relation};
use crate::paths::Paths;
use crate::platform::Os;
use crate::policy::Block;
use crate::{Error, Result, bail, net, receipts, self_update};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SCHEMA: u32 = 1;

/// Published by the registry workflow as a release asset of the registry repository.
pub const DEFAULT_URL: &str = "https://github.com/rustyardorg/rustyard/releases/download/registry/index.json";

pub const BUNDLED: &str = include_str!("../../../registry/index.json");

/// Popular swaps the app and the website show first, by incumbent id. Each
/// shows only if the registry still lists an alternative for it.
pub const FEATURED: [&str; 4] = ["vscode", "grep", "tmux", "bash"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Index {
    pub schema: u32,
    /// RFC 3339 UTC timestamp. Used to refuse rollbacks to older indexes.
    pub generated_at: String,
    pub apps: Vec<App>,
    #[serde(default)]
    pub incumbents: Vec<Incumbent>,
    /// Rustyard's own newest release, so it can update itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rustyard: Option<self_update::Release>,
    /// Applications and releases maintainers pulled (`registry/security.toml`).
    /// The builder already leaves them out; clients use the list to refuse
    /// them and to warn about copies already installed. Older clients ignore it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocked: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct App {
    pub manifest: Manifest,
    #[serde(default)]
    pub meta: Meta,
}

/// Data derived from GitHub by the registry builder.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    pub description: String,
    pub stars: u64,
    pub license: Option<String>,
    pub homepage: Option<String>,
    pub archived: bool,
    pub pushed_at: Option<String>,
    /// Share of the repository's code that is Rust, 0–100.
    pub rust_percent: u8,
    pub crate_name: Option<String>,
    pub latest_version: Option<String>,
    pub released_at: Option<String>,
    /// Installable assets of the latest release, plus checksum and signature files.
    pub assets: Vec<Asset>,
    /// Operating systems with a resolvable installation method.
    pub platforms: Vec<Os>,
    /// Logo: the manifest's `icon`, else the owning organisation's avatar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The manifest's `unofficial`: the service this is an unofficial
    /// client for. Here rather than in the manifest so older clients, which
    /// ignore unknown fields in `meta`, still accept the index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unofficial: Option<String>,
    /// GitHub's ids for the repository and its owner. They survive renames;
    /// the registry builder holds an application whose ids change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<u64>,
    /// Rust is the repository's second largest language, not its largest.
    /// Such apps are listed and labelled, but Oxidize never suggests them
    /// as replacements. Derived from GitHub, never set in a manifest.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub partial_rust: bool,
    /// When GitHub created the repository (RFC 3339).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The repository is not established (`policy::established`): few
    /// people use it yet, so a bad release is less likely to be noticed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub new_project: bool,
    /// SHA-256 (hex) of offered files that GitHub has a build attestation
    /// for: built by GitHub Actions in the application's repository.
    /// Looked up for new projects only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attested: Vec<String>,
}

pub const MIN_RUST_PERCENT: u8 = 30;

/// How much of a repository is Rust, judged from GitHub's bytes per language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RustShare {
    /// Rust is the largest language.
    Main,
    /// Rust is the second largest language: listed as "Partly Rust".
    Partial,
}

/// Rust's share of the code in percent and whether it qualifies: Rust must
/// be at least [`MIN_RUST_PERCENT`] and the largest or second largest
/// language. Otherwise the reason it does not.
pub fn rust_share(languages: &BTreeMap<String, u64>) -> std::result::Result<(u8, RustShare), String> {
    let total: u64 = languages.values().sum();
    let rust = languages.get("Rust").copied().unwrap_or(0);
    let percent = (rust * 100).checked_div(total).unwrap_or(0) as u8;
    let mut larger: Vec<(&str, u64)> = languages
        .iter()
        .filter(|(_, b)| **b > rust)
        .map(|(l, b)| (l.as_str(), *b))
        .collect();
    larger.sort_by_key(|a| std::cmp::Reverse(a.1));
    let share = match larger.len() {
        _ if rust == 0 => None,
        0 => Some(RustShare::Main),
        1 => Some(RustShare::Partial),
        _ => None,
    };
    match share {
        Some(s) if percent >= MIN_RUST_PERCENT => Ok((percent, s)),
        _ => Err(format!(
            "not mainly Rust (Rust is {percent}% of the code; it must be at least {MIN_RUST_PERCENT}% and the largest or second largest language{})",
            match larger.as_slice() {
                [] => String::new(),
                l => format!(
                    "; larger: {}",
                    l.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", ")
                ),
            }
        )),
    }
}

/// Well-known existing software that Rust applications can replace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Incumbent {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Executable names that reveal it is installed.
    #[serde(default)]
    pub commands: Vec<String>,
    /// Names it has in the Start menu, /Applications or a Linux app menu.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<String>,
    /// Limit detection to these systems (a `find.exe` on Windows is not GNU find).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub os: Vec<Os>,
}

impl App {
    pub fn id(&self) -> &str {
        &self.manifest.id
    }
    pub fn description(&self) -> &str {
        self.manifest.description.as_deref().unwrap_or(&self.meta.description)
    }
    pub fn supports(&self, os: Os) -> bool {
        self.meta.platforms.contains(&os)
    }
    pub fn unofficial(&self) -> Option<&str> {
        self.meta.unofficial.as_deref().or(self.manifest.unofficial.as_deref())
    }
    pub fn unofficial_note(&self) -> Option<String> {
        self.unofficial()
            .map(|s| format!("Unofficial {s} client: not made or approved by {s}."))
    }
    pub fn partial_rust(&self) -> bool {
        self.meta.partial_rust
    }
    pub fn new_project(&self) -> bool {
        self.meta.new_project
    }
    pub fn new_project_note(&self) -> Option<String> {
        self.new_project().then(|| {
            format!(
                "New project: {}{}. Rustyard reviewed it when it was listed, but does not check each release, \
                 and few people use it yet, so a bad release is less likely to be noticed.",
                stars(self.meta.stars),
                self.meta
                    .created_at
                    .as_deref()
                    .and_then(month_year)
                    .map(|m| format!(", on GitHub since {m}"))
                    .unwrap_or_default()
            )
        })
    }
    /// What to tell someone about to install a new project's file
    /// (`sha256`, when it is known). Empty for other apps.
    pub fn new_project_warning(&self, sha256: Option<&str>) -> Vec<String> {
        let Some(note) = self.new_project_note() else {
            return Vec::new();
        };
        let mut lines = vec![note];
        let source = self.manifest.github().map(|(owner, repo)| format!("{owner}/{repo}"));
        if let Some(source) = &source {
            lines.push(format!(
                "Published by {} on GitHub: {}",
                source, self.manifest.repository
            ));
        }
        if let Some(sha) = sha256 {
            let attested = self.meta.attested.iter().any(|a| a.eq_ignore_ascii_case(sha));
            lines.push(match (attested, &source) {
                (true, Some(source)) => format!("GitHub confirms this file was built by GitHub Actions in {source}."),
                _ => "GitHub has no build record for this file, so it may have been built on the publisher's own computer."
                    .to_string(),
            });
        }
        lines
    }
    pub fn partial_rust_note(&self) -> Option<String> {
        self.partial_rust().then(|| {
            format!(
                "Partly written in Rust: Rust is {}% of the code, and another language makes up more.",
                self.meta.rust_percent
            )
        })
    }
}

fn stars(n: u64) -> String {
    if n == 1 { "1 star".into() } else { format!("{n} stars") }
}

/// "November 2026" for an RFC 3339 timestamp.
fn month_year(rfc3339: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let year = rfc3339.get(0..4)?;
    let month: usize = rfc3339.get(5..7)?.parse().ok()?;
    Some(format!("{} {year}", MONTHS.get(month.checked_sub(1)?)?))
}

fn normalized(s: &str) -> impl Iterator<Item = char> {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase)
}

/// Lowercase alphanumerics only: "VS Code" and "vscode" compare equal.
pub fn normalize(s: &str) -> String {
    normalized(s).collect()
}

impl Incumbent {
    pub fn matches(&self, name: &str) -> bool {
        self.matches_normalized(&normalize(name))
    }

    /// Search asks this tens of thousands of times, so it builds no strings
    /// and stops at the first character that differs.
    pub(crate) fn matches_normalized(&self, n: &str) -> bool {
        let same = |s: &str| normalized(s).eq(n.chars());
        !n.is_empty() && (same(&self.id) || same(&self.name) || self.aliases.iter().any(|a| same(a)))
    }
}

impl Index {
    pub fn parse(bytes: &[u8]) -> Result<Index> {
        let index: Index = serde_json::from_slice(bytes)?;
        index.validate()?;
        Ok(index)
    }

    /// Client-side checks on a downloaded index: supported schema, and
    /// every manifest passes the same validation CI applies.
    pub fn validate(&self) -> Result<()> {
        if self.schema != SCHEMA {
            bail!(
                "registry schema {} is not supported by this version of Rustyard; please update",
                self.schema
            );
        }
        for app in &self.apps {
            let problems = app.manifest.validate();
            if !problems.is_empty() {
                bail!(
                    "registry entry `{}` is invalid: {}",
                    app.manifest.id,
                    problems.join("; ")
                );
            }
            for a in &app.meta.assets {
                if !a.url.starts_with("https://") {
                    bail!("registry entry `{}` has a non-HTTPS asset URL", app.manifest.id);
                }
            }
        }
        Ok(())
    }

    /// The block covering application `id` at `version`, or the download with this SHA-256.
    pub fn block(&self, id: &str, version: Option<&str>, sha256: Option<&str>) -> Option<&Block> {
        self.blocked.iter().find(|b| b.covers(id, version, sha256))
    }

    pub fn blocked_installs<'a>(
        &'a self,
        installed: &'a [receipts::Receipt],
    ) -> Vec<(&'a receipts::Receipt, &'a Block)> {
        installed
            .iter()
            .filter_map(|r| Some((r, self.block(&r.id, Some(&r.version), r.sha256.as_deref())?)))
            .collect()
    }

    pub fn app(&self, id: &str) -> Option<&App> {
        self.apps.iter().find(|a| a.manifest.id == id)
    }

    pub fn incumbent(&self, name: &str) -> Option<&Incumbent> {
        let n = normalize(name);
        self.incumbents.iter().find(|i| i.matches_normalized(&n))
    }

    pub fn incumbent_name<'a>(&'a self, alt: &'a str) -> &'a str {
        self.incumbent(alt).map(|i| i.name.as_str()).unwrap_or(alt)
    }

    pub fn alternatives_for(&self, inc: &Incumbent) -> Vec<(&App, Relation, Option<&str>)> {
        let mut out: Vec<_> = self
            .apps
            .iter()
            .filter_map(|app| {
                app.manifest
                    .alternatives_to
                    .iter()
                    .find(|alt| inc.matches(alt.name()))
                    .map(|alt| (app, alt.relation(), alt.notes()))
            })
            .collect();
        out.sort_by(|a, b| {
            (a.0.partial_rust().cmp(&b.0.partial_rust()))
                .then(a.1.cmp(&b.1))
                .then(b.0.meta.stars.cmp(&a.0.meta.stars))
        });
        out
    }
}

/// Load the newest index available locally: the cached download, or the
/// snapshot compiled into the binary.
pub fn load(paths: &Paths) -> Index {
    let bundled = Index::parse(BUNDLED.as_bytes()).expect("bundled registry index is valid");
    match std::fs::read(cache_file(paths))
        .ok()
        .and_then(|b| Index::parse(&b).ok())
    {
        Some(cached) if cached.generated_at >= bundled.generated_at => cached,
        _ => bundled,
    }
}

fn cache_file(paths: &Paths) -> std::path::PathBuf {
    paths.cache.join("index.json")
}

fn etag_file(paths: &Paths) -> std::path::PathBuf {
    paths.cache.join("index.etag")
}

pub enum SyncOutcome {
    Unchanged,
    Updated(Index),
}

/// Download the index if it changed. Refuses indexes that fail validation
/// or that are older than the one already in use (rollback protection).
pub fn sync(paths: &Paths, url: &str, current: &Index) -> Result<SyncOutcome> {
    let etag = std::fs::read_to_string(etag_file(paths)).ok();
    let have_cache = cache_file(paths).exists();
    match net::get_if_changed(url, etag.as_deref().filter(|_| have_cache))? {
        net::Fetched::NotModified => Ok(SyncOutcome::Unchanged),
        net::Fetched::Body { bytes, etag } => {
            let index = Index::parse(&bytes).map_err(|e| Error::new(format!("registry rejected: {e}")))?;
            if index.generated_at < current.generated_at {
                bail!("registry rejected: it is older than the registry already in use");
            }
            receipts::write_atomic(&cache_file(paths), &bytes)?;
            if let Some(tag) = etag {
                receipts::write_atomic(&etag_file(paths), tag.as_bytes())?;
            }
            if index.generated_at == current.generated_at && index == *current {
                return Ok(SyncOutcome::Unchanged);
            }
            Ok(SyncOutcome::Updated(index))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_project() -> App {
        let mut app = Index::parse(BUNDLED.as_bytes()).unwrap().apps.remove(0);
        app.manifest.repository = "https://github.com/someone/tool".into();
        app.meta.new_project = true;
        app.meta.stars = 1;
        app.meta.created_at = Some("2026-02-11T08:00:00Z".into());
        app
    }

    #[test]
    fn a_new_project_says_what_is_known_about_its_file() {
        let sha = "ab".repeat(32);
        let mut app = new_project();
        let warning = app.new_project_warning(Some(&sha));
        assert!(
            warning[0].starts_with("New project: 1 star, on GitHub since February 2026."),
            "{warning:?}"
        );
        assert_eq!(
            warning[1],
            "Published by someone/tool on GitHub: https://github.com/someone/tool"
        );
        assert!(warning[2].starts_with("GitHub has no build record"), "{warning:?}");

        app.meta.attested = vec![sha.clone()];
        let warning = app.new_project_warning(Some(&sha));
        assert_eq!(
            warning[2],
            "GitHub confirms this file was built by GitHub Actions in someone/tool."
        );
        assert_eq!(app.new_project_warning(None).len(), 2);
    }

    #[test]
    fn established_projects_have_no_warning() {
        let mut app = new_project();
        app.meta.new_project = false;
        assert!(app.new_project_note().is_none());
        assert!(app.new_project_warning(Some(&"ab".repeat(32))).is_empty());
    }

    #[test]
    fn bundled_index_is_valid() {
        let index = Index::parse(BUNDLED.as_bytes()).unwrap();
        assert!(!index.apps.is_empty());
        let mut ids: Vec<_> = index.apps.iter().map(|a| a.id()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), index.apps.len(), "duplicate ids");
    }

    #[test]
    fn normalize_names() {
        assert_eq!(normalize("VS Code"), "vscode");
        assert_eq!(normalize("Visual-Studio Code"), "visualstudiocode");
    }

    #[test]
    fn unofficial_reaches_clients_through_meta() {
        let mut index = Index::parse(BUNDLED.as_bytes()).unwrap();
        let app = &mut index.apps[0];
        app.manifest.unofficial = Some("Instagram".into());
        app.meta.unofficial = Some("Instagram".into());
        let json = serde_json::to_string(&index).unwrap();
        let parsed = Index::parse(json.as_bytes()).unwrap();
        let app = &parsed.apps[0];
        assert_eq!(app.unofficial(), Some("Instagram"));
        assert_eq!(
            app.unofficial_note().as_deref(),
            Some("Unofficial Instagram client: not made or approved by Instagram.")
        );
        // Older clients read `manifest` with unknown fields refused and
        // ignore unknown fields in `meta`.
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(value["apps"][0]["manifest"].get("unofficial").is_none());
        assert_eq!(value["apps"][0]["meta"]["unofficial"], "Instagram");
        assert_eq!(parsed.apps[1].unofficial(), None);
    }

    #[test]
    fn blocks_reach_new_clients_and_older_ones_still_accept_the_index() {
        let mut index = Index::parse(BUNDLED.as_bytes()).unwrap();
        index.blocked.push(Block {
            app: "foo".into(),
            versions: vec!["v1.4.0".into()],
            sha256: vec![],
            reason: "Compromised.".into(),
            date: "2026-12-17".into(),
        });
        let json = serde_json::to_string(&index).unwrap();
        let parsed = Index::parse(json.as_bytes()).unwrap();
        assert_eq!(parsed.block("foo", Some("1.4.0"), None).unwrap().reason, "Compromised.");
        assert!(parsed.block("foo", Some("1.4.1"), None).is_none());
        assert!(parsed.block("bar", Some("1.4.0"), None).is_none());

        // The index as clients before 0.6 read it: no `blocked`, unknown fields ignored.
        #[derive(Deserialize)]
        #[allow(dead_code)]
        struct OldIndex {
            schema: u32,
            generated_at: String,
            apps: Vec<App>,
            #[serde(default)]
            incumbents: Vec<Incumbent>,
            #[serde(default)]
            rustyard: Option<self_update::Release>,
        }
        let old: OldIndex = serde_json::from_str(&json).unwrap();
        assert_eq!(old.apps.len(), index.apps.len());
        let receipt = |version: &str, sha256: Option<&str>| receipts::Receipt {
            id: "foo".into(),
            name: "Foo".into(),
            version: version.into(),
            method: receipts::Method::Managed {
                format: crate::assets::Format::Zip,
            },
            source: String::new(),
            verification: receipts::Verification::Unverified,
            installed_at: 0,
            files: vec![],
            executables: vec![],
            launch: None,
            gui: false,
            replaces: vec![],
            copies: Default::default(),
            sha256: sha256.map(str::to_string),
        };
        let mut parsed = parsed;
        parsed.blocked[0].sha256.push("ab".repeat(32));
        let installed = [
            receipt("v1.4.0", None),
            receipt("v1.3.0", Some(&"AB".repeat(32))),
            receipt("v1.3.0", None),
        ];
        let hits = parsed.blocked_installs(&installed);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[1].0.version, "v1.3.0");
        index.blocked.clear();
        assert!(!serde_json::to_string(&index).unwrap().contains("\"blocked\""));
    }

    #[test]
    fn rust_must_be_largest_or_second_largest() {
        let langs = |l: &[(&str, u64)]| l.iter().map(|(n, b)| (n.to_string(), *b)).collect();
        assert_eq!(
            rust_share(&langs(&[("Rust", 90), ("C", 10)])),
            Ok((90, RustShare::Main))
        );
        // OpenIDEA on 17 December 2026: TypeScript 45.7 MB, Rust 35.8 MB.
        let openidea = langs(&[("TypeScript", 45_686_542), ("Rust", 35_759_825), ("CSS", 1_294_385)]);
        assert_eq!(rust_share(&openidea), Ok((43, RustShare::Partial)));
        let third = rust_share(&langs(&[("Go", 40), ("TypeScript", 31), ("Rust", 30)])).unwrap_err();
        assert!(third.contains("larger: Go, TypeScript"), "{third}");
        assert!(rust_share(&langs(&[("TypeScript", 75), ("Rust", 25)])).is_err());
        assert!(
            rust_share(&langs(&[
                ("Rust", 20),
                ("C", 10),
                ("Go", 10),
                ("Zig", 10),
                ("Lua", 10),
                ("Nix", 10)
            ]))
            .is_err()
        );
        assert!(rust_share(&langs(&[("C", 10)])).is_err());
        assert!(rust_share(&BTreeMap::new()).is_err());
    }

    #[test]
    fn partial_rust_comes_last_and_is_left_out_of_old_indexes() {
        let mut index = Index::parse(BUNDLED.as_bytes()).unwrap();
        let grep = index.incumbent("grep").unwrap().clone();
        let first = index.alternatives_for(&grep)[0].0.id().to_string();
        index
            .apps
            .iter_mut()
            .find(|a| a.id() == first)
            .unwrap()
            .meta
            .partial_rust = true;
        let after = index.alternatives_for(&grep);
        assert_eq!(after.last().unwrap().0.id(), first);
        let json = serde_json::to_value(&index).unwrap();
        let apps = json["apps"].as_array().unwrap();
        assert_eq!(
            apps.iter().filter(|a| a["meta"].get("partial_rust").is_some()).count(),
            1
        );
        let app = index.app(&first).unwrap();
        assert!(
            app.partial_rust_note()
                .unwrap()
                .contains(&format!("{}%", app.meta.rust_percent))
        );
    }

    #[test]
    fn rejects_bad_schema() {
        let bad = r#"{"schema": 99, "generated_at": "2030-01-01T00:00:00Z", "apps": []}"#;
        assert!(Index::parse(bad.as_bytes()).is_err());
    }
}
