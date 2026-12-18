//! The public shape of registry data, for agents and other programs:
//! `rustyard … --json`, the files under rustyard.store/api/v1/ and the MCP
//! servers all return these records. They are versioned apart from the
//! index ([`SCHEMA`]), so the index can change without breaking callers.
//! Fields are only added within a schema version, never renamed or removed.

use crate::compat::Outcome;
use crate::install::{self, Plan};
use crate::manifest::{Kind, Relation};
use crate::platform::{Arch, Os};
use crate::receipts::{Receipt, Verification};
use crate::registry::{App, Incumbent, Index};
use crate::search::Hit;
use serde::Serialize;
use std::collections::BTreeMap;

pub const SCHEMA: u32 = 1;

pub const SITE: &str = "https://rustyard.store";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppRecord {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub gui: bool,
    pub description: String,
    pub category: Option<String>,
    pub replaces: Vec<Replaces>,
    pub platforms: Vec<Os>,
    pub latest_version: Option<String>,
    pub released_at: Option<String>,
    pub stars: u64,
    pub license: Option<String>,
    /// Share of the code that is Rust, 0–100.
    pub rust_percent: u8,
    /// Rust is the second largest language, not the largest.
    pub partly_rust: bool,
    /// The service this is an unofficial client for.
    pub unofficial: Option<String>,
    /// Under 1,000 stars, and under 100 or under six months old: Rustyard does not check
    /// its releases, and few people use it yet.
    pub new_project: bool,
    pub archived: bool,
    pub repository: String,
    pub homepage: Option<String>,
    /// Package names in other package managers, by manager key
    /// (`apt`, `homebrew-cask`, `winget`, ...).
    pub packages: BTreeMap<String, String>,
    pub page: String,
    pub install: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Replaces {
    pub name: String,
    /// Id of the program in `incumbents.json`, when Rustyard knows it.
    pub id: Option<String>,
    /// `direct`: same job, similar workflow. `partial`: overlaps, but
    /// differs in scope or workflow.
    pub relation: Relation,
    /// What it does not do yet, or how it differs.
    pub notes: Option<String>,
    /// The system the comparison in `notes` was made on.
    pub compared_on: Option<Os>,
    /// When that comparison was last checked (`YYYY-MM-DD`).
    pub checked: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppDetail {
    #[serde(flatten)]
    pub app: AppRecord,
    pub binaries: Vec<String>,
    /// Files of the release Rustyard offers, with GitHub's SHA-256 when known.
    pub files: Vec<File>,
    /// Rustyard's compatibility tests of that release, one per platform
    /// tested. A platform missing here was not tested.
    pub tested: Vec<Tested>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tested {
    /// `linux-x86_64`, `macos-aarch64`, `windows-x86_64` and so on.
    pub platform: String,
    pub os: Os,
    pub arch: Arch,
    pub version: String,
    /// `starts`: it installed and every program it placed started.
    /// `fails`: it did not install, or a program did not start.
    pub outcome: Outcome,
    pub tested_at: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct File {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchResult {
    #[serde(flatten)]
    pub app: AppRecord,
    /// Set when the app is an alternative to the program searched for.
    pub alternative_to: Option<Matched>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Matched {
    pub name: String,
    pub relation: Relation,
}

/// A well-known program and the Rust applications that replace it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IncumbentRecord {
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
    /// Best first: direct before partial, then by stars; partly-Rust apps last.
    pub alternatives: Vec<Alternative>,
    /// The page on rustyard.store, when it has alternatives.
    pub page: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alternative {
    pub id: String,
    pub name: String,
    pub relation: Relation,
    pub notes: Option<String>,
    pub compared_on: Option<Os>,
    pub checked: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Category {
    pub id: String,
    pub apps: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct List<T> {
    pub schema: u32,
    pub generated_at: String,
    pub items: Vec<T>,
}

impl<T> List<T> {
    pub fn new(index: &Index, items: Vec<T>) -> Self {
        List {
            schema: SCHEMA,
            generated_at: index.generated_at.clone(),
            items,
        }
    }
}

/// Text from other people's repositories, as records carry it: without
/// control or text-direction characters, on one line, and at most `max`
/// characters. Agents read it; it should not be able to pass for anything
/// but a description.
pub fn clean(text: &str, max: usize) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let one_line: String = words
        .join(" ")
        .chars()
        .filter(|c| !crate::manifest::hides_text(*c))
        .collect();
    if one_line.chars().count() <= max {
        return one_line;
    }
    let mut cut: String = one_line.chars().take(max - 1).collect();
    cut.push('…');
    cut
}

pub const DESCRIPTION_MAX: usize = 400;

pub fn app_page(id: &str) -> String {
    format!("{SITE}/apps/{id}/")
}

pub fn record(index: &Index, app: &App) -> AppRecord {
    let m = &app.manifest;
    let meta = &app.meta;
    AppRecord {
        id: m.id.clone(),
        name: m.name.clone(),
        kind: m.kind,
        gui: m.gui,
        description: clean(app.description(), DESCRIPTION_MAX),
        category: m.category.clone(),
        replaces: m
            .alternatives_to
            .iter()
            .map(|alt| Replaces {
                name: index.incumbent_name(alt.name()).to_string(),
                id: index.incumbent(alt.name()).map(|i| i.id.clone()),
                relation: alt.relation(),
                notes: alt.notes().map(|n| clean(n, DESCRIPTION_MAX)),
                compared_on: alt.compared_on(),
                checked: alt.checked().map(str::to_string),
            })
            .collect(),
        platforms: Os::ALL.iter().copied().filter(|o| app.supports(*o)).collect(),
        latest_version: meta.latest_version.clone(),
        released_at: meta.released_at.clone(),
        stars: meta.stars,
        license: meta
            .license
            .clone()
            .filter(|l| !l.is_empty() && !["NOASSERTION", "Other"].contains(&l.as_str())),
        rust_percent: meta.rust_percent,
        partly_rust: app.partial_rust(),
        unofficial: app.unofficial().map(|u| clean(u, 64)),
        new_project: app.new_project(),
        archived: meta.archived,
        repository: m.repository.clone(),
        homepage: meta.homepage.clone().filter(|h| !h.is_empty()),
        packages: m.packages.clone(),
        page: app_page(&m.id),
        install: format!("rustyard install {}", m.id),
    }
}

pub fn detail(index: &Index, app: &App) -> AppDetail {
    AppDetail {
        app: record(index, app),
        binaries: app.manifest.binaries.clone(),
        files: app
            .meta
            .assets
            .iter()
            .map(|a| File {
                name: a.name.clone(),
                url: a.url.clone(),
                size: a.size,
                sha256: a
                    .digest
                    .as_deref()
                    .and_then(|d| d.strip_prefix("sha256:"))
                    .map(str::to_string),
            })
            .collect(),
        tested: app
            .meta
            .tested
            .iter()
            .filter(|r| r.describes(app))
            .map(|r| Tested {
                platform: r.platform.key(),
                os: r.platform.os,
                arch: r.platform.arch,
                version: r.version.clone(),
                outcome: r.outcome,
                tested_at: r.tested_at.clone(),
                detail: r.detail.clone(),
            })
            .collect(),
    }
}

pub fn search_result(index: &Index, hit: &Hit) -> SearchResult {
    SearchResult {
        app: record(index, hit.app),
        alternative_to: hit.replaces.as_ref().map(|(name, relation)| Matched {
            name: name.clone(),
            relation: *relation,
        }),
    }
}

pub fn incumbent(index: &Index, inc: &Incumbent) -> IncumbentRecord {
    let alternatives: Vec<Alternative> = index
        .alternatives_for(inc)
        .into_iter()
        .map(|(app, relation, notes)| {
            let alt = app.alternative_to(inc);
            Alternative {
                id: app.id().to_string(),
                name: app.manifest.name.clone(),
                relation,
                notes: notes.map(|n| clean(n, DESCRIPTION_MAX)),
                compared_on: alt.and_then(|a| a.compared_on()),
                checked: alt.and_then(|a| a.checked()).map(str::to_string),
            }
        })
        .collect();
    IncumbentRecord {
        id: inc.id.clone(),
        name: inc.name.clone(),
        aliases: inc.aliases.clone(),
        page: (!alternatives.is_empty()).then(|| format!("{SITE}/alternatives/{}/", inc.id)),
        alternatives,
    }
}

pub fn categories(index: &Index) -> Vec<Category> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for app in &index.apps {
        if let Some(c) = app.manifest.category.as_deref() {
            *counts.entry(c).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .map(|(id, apps)| Category {
            id: id.to_string(),
            apps,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Installed {
    pub id: String,
    pub name: String,
    pub version: String,
    /// How it was installed, in words.
    pub method: String,
    /// How the download was checked, in words.
    pub verification: String,
    /// Rustyard checked the download against a checksum. False for package
    /// managers, which do their own checks.
    pub verified: bool,
    pub programs: Vec<String>,
    /// A newer version in the registry.
    pub update: Option<String>,
    /// Why maintainers pulled this copy, when they did. Remove it.
    pub pulled: Option<String>,
}

/// Rustyard checked the download against a checksum itself. A package
/// manager's own checks are not counted: Rustyard cannot see them.
fn checked(v: Verification) -> bool {
    v.is_verified() && v != Verification::PackageManager
}

pub fn installed(index: &Index, receipts: &[Receipt]) -> Vec<Installed> {
    let updates = install::updates(index, receipts);
    receipts
        .iter()
        .map(|r| Installed {
            id: r.id.clone(),
            name: r.name.clone(),
            version: r.version.clone(),
            method: r.method.label(),
            verification: r.verification.label().to_string(),
            verified: checked(r.verification),
            programs: r
                .executables
                .iter()
                .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .collect(),
            update: updates.iter().find(|u| u.id == r.id).map(|u| u.latest.clone()),
            pulled: index
                .block(&r.id, Some(&r.version), r.sha256.as_deref())
                .map(|b| format!("{} ({})", b.reason, b.date)),
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanRecord {
    pub version: String,
    /// One sentence: what is downloaded from where, or which package manager runs.
    pub summary: String,
    pub method: String,
    /// How the download will be checked, in words.
    pub verification: String,
    /// Rustyard will check the download against a checksum. False for
    /// package managers, which do their own checks.
    pub verified: bool,
    pub needs_admin: bool,
    /// Rustyard finishes the installation itself; otherwise a system
    /// installer opens.
    pub automatic: bool,
    /// The package manager command that will run.
    pub command: Option<String>,
    pub notes: Vec<String>,
}

pub fn plan(plan: &Plan) -> PlanRecord {
    PlanRecord {
        version: plan.version.clone(),
        summary: plan.summary(),
        method: plan.method_label(),
        verification: plan.verification.label().to_string(),
        verified: checked(plan.verification),
        needs_admin: plan.elevated,
        automatic: plan.is_automatic(),
        command: plan.command(),
        notes: plan.notes.clone(),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LocalDetail {
    #[serde(flatten)]
    pub app: AppDetail,
    pub this_computer: OnThisComputer,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OnThisComputer {
    /// The installed version, when Rustyard installed it.
    pub installed: Option<String>,
    /// What `rustyard install` (or `update`) would do.
    pub plan: Option<PlanRecord>,
    /// Why it cannot be installed here.
    pub unavailable: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::bundled;
    use crate::search::search;

    fn index() -> Index {
        Index::parse(bundled().as_bytes()).unwrap()
    }

    #[test]
    fn record_has_the_facts_agents_need() {
        let index = index();
        let rg = record(&index, index.app("ripgrep").unwrap());
        assert_eq!(rg.name, "ripgrep");
        assert_eq!(rg.page, "https://rustyard.store/apps/ripgrep/");
        assert_eq!(rg.install, "rustyard install ripgrep");
        assert!(rg.replaces.iter().any(|r| r.id.as_deref() == Some("grep")));
        assert!(!rg.platforms.is_empty());
        let v = serde_json::to_value(&rg).unwrap();
        assert_eq!(v["kind"], "application");
        assert_eq!(v["replaces"][0]["relation"], "direct");
    }

    #[test]
    fn detail_lists_files_with_plain_sha256() {
        let index = index();
        let d = detail(&index, index.app("alacritty").unwrap());
        assert!(!d.files.is_empty());
        assert!(
            d.files
                .iter()
                .filter_map(|f| f.sha256.as_deref())
                .all(|s| s.len() == 64 && !s.contains(':'))
        );
        let v = serde_json::to_value(&d).unwrap();
        assert_eq!(v["id"], "alacritty");
    }

    #[test]
    fn search_result_says_what_it_replaces() {
        let index = index();
        let hits = search(&index, "grep", None);
        let r = search_result(&index, &hits[0]);
        assert_eq!(r.app.id, "ripgrep");
        assert_eq!(r.alternative_to.unwrap().name, "grep");
    }

    #[test]
    fn clean_keeps_registry_text_on_one_plain_line() {
        assert_eq!(clean("A  fast\n\ntool", 100), "A fast tool");
        assert_eq!(clean("evil\u{202E}txt.exe\u{0007}", 100), "eviltxt.exe");
        assert_eq!(clean("abcdef", 4), "abc…");
    }

    #[test]
    fn incumbents_and_categories() {
        let index = index();
        let grep = index.incumbent("grep").unwrap();
        let r = incumbent(&index, grep);
        assert_eq!(r.alternatives[0].id, "ripgrep");
        assert_eq!(r.page.as_deref(), Some("https://rustyard.store/alternatives/grep/"));
        let cats = categories(&index);
        assert_eq!(
            cats.iter().map(|c| c.apps).sum::<usize>(),
            index.apps.iter().filter(|a| a.manifest.category.is_some()).count()
        );
    }
}
