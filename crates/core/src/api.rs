//! The public shape of registry data, for agents and other programs:
//! `rustyard … --json`, the files under rustyard.store/api/v1/ and the MCP
//! servers all return these records. They are versioned apart from the
//! index ([`SCHEMA`]), so the index can change without breaking callers.
//! Fields are only added within a schema version, never renamed or removed.

use crate::compat::Outcome;
use crate::features::{Claim, Feature, Source, State, state_of};
use crate::install::{self, Plan};
use crate::manifest::{Kind, Relation};
use crate::platform::{Arch, Os};
use crate::receipts::{Receipt, Verification};
use crate::registry::{App, Incumbent, Index};
use crate::search::{Found, Hit, Query};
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
    /// Every file Rustyard downloads came from GitHub Actions in the app's
    /// own repository: attested by GitHub, or uploaded from a tag on the
    /// default branch. `false` when at least one did not, `None` when it
    /// installs only through package managers or was not looked up yet.
    pub verified_build: Option<bool>,
    /// Crates in the offered release with a serious vulnerability that was
    /// public at least 90 days before it came out.
    pub advisories: Vec<crate::registry::Advisory>,
    pub archived: bool,
    pub repository: String,
    pub homepage: Option<String>,
    /// Package names in other package managers, by manager key
    /// (`apt`, `homebrew-cask`, `winget`, ...).
    pub packages: BTreeMap<String, String>,
    pub page: String,
    pub install: String,
    /// Words the app is also found by.
    pub keywords: Vec<String>,
    /// Features the app is known to have or lack, from `features.json`. A
    /// feature not listed is unknown, not missing.
    pub features: Vec<HasFeature>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HasFeature {
    /// Id in `features.json`.
    pub id: String,
    pub name: String,
    /// `yes`, `partial`, `plugin` (with a plugin for the app), `planned` or `no`.
    pub state: State,
    /// The systems it holds on; empty means all.
    pub os: Vec<Os>,
}

/// Where a feature claim comes from: the project's own words.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FeatureEvidence {
    /// Id in `features.json`.
    pub id: String,
    /// `extracted` (read from the project's own pages), `maintainer`, `author`
    /// or `upstream` (the project's metadata).
    pub source: Source,
    /// The page that says so.
    pub url: String,
    /// The words on that page, exactly.
    pub quote: Option<String>,
    /// When a person opened the page and agreed (`YYYY-MM-DD`). Null: no
    /// person has checked the claim yet.
    pub checked: Option<String>,
    pub note: Option<String>,
}

/// A feature apps can have.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FeatureRecord {
    pub id: String,
    pub name: String,
    /// Other words for it.
    pub aliases: Vec<String>,
    /// The categories it is about; empty means all.
    pub applies_to: Vec<String>,
    pub description: Option<String>,
    /// How many apps are known to have it, at least in part.
    pub apps: usize,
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
    /// Where each claim in `features` comes from.
    pub feature_evidence: Vec<FeatureEvidence>,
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
    /// What is known of the features the search asked for, for this app.
    /// Null when it asked for none.
    pub coverage: Option<Coverage>,
}

/// One app against the features a search asked for, by id. Each asked
/// feature is in exactly one list.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Coverage {
    /// Features the app is known to have.
    pub has: Vec<String>,
    /// Features it has only in part or with a plugin.
    pub partly: Vec<String>,
    /// Features it is known not to have.
    pub lacks: Vec<String>,
    /// Features it does not have yet but plans to.
    pub planned: Vec<String>,
    /// Features no claim speaks of for it: unknown, not missing.
    pub unknown: Vec<String>,
}

/// A feature by id and name.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FeatureRef {
    pub id: String,
    pub name: String,
}

/// How a search used features, so an agent can show what it understood.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FeaturesAsked {
    /// Features the words name. Apps known to have them rank higher and
    /// apps known to lack them lower; none is required.
    pub read: Vec<FeatureRef>,
    /// Features the words ask to leave out ("without telemetry"). Apps known
    /// to have them rank lower; none is left out.
    pub read_without: Vec<FeatureRef>,
    /// Features the search requires. Apps known to have every one come
    /// first; apps no claim speaks of for one are kept only with
    /// `include_unknown`.
    pub need: Vec<FeatureRef>,
    /// Features no app found is known to have.
    pub without: Vec<FeatureRef>,
    /// Whether apps no claim speaks of for a needed feature were kept.
    pub include_unknown: bool,
    /// Apps left out only because no claim says whether they have a needed
    /// feature. Unknown, not missing: `include_unknown` lists them.
    pub unknown_left_out: usize,
}

/// A query read as features, without searching.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Resolution {
    /// Features the words name.
    pub features: Vec<ResolvedFeature>,
    /// Features the words ask to leave out ("without telemetry").
    pub without: Vec<ResolvedFeature>,
    /// The other words that mean something, which search matches against
    /// names, descriptions, keywords and what apps replace. Words the query
    /// asks to leave out are not among them.
    pub other_words: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedFeature {
    pub id: String,
    pub name: String,
    /// The words of the query that named it.
    pub words: String,
}

/// Apps side by side on features.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Comparison {
    pub apps: Vec<ComparedApp>,
    pub features: Vec<ComparedFeature>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComparedApp {
    pub id: String,
    pub name: String,
    pub page: String,
}

/// One feature for each compared app, in the order of `apps`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComparedFeature {
    pub id: String,
    pub name: String,
    pub cells: Vec<Cell>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cell {
    /// Id of the app.
    pub app: String,
    /// Null: unknown, no claim yet, which is not the same as `no`.
    pub state: Option<State>,
    /// The systems the claim holds on; empty means all.
    pub os: Vec<Os>,
    /// Where the claim comes from. Null when there is no claim.
    pub evidence: Option<FeatureEvidence>,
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
        verified_build: meta.verified_build,
        advisories: meta.advisories.clone(),
        archived: meta.archived,
        repository: m.repository.clone(),
        homepage: meta.homepage.clone().filter(|h| !h.is_empty()),
        packages: m.packages.clone(),
        page: app_page(&m.id),
        install: format!("rustyard install {}", m.id),
        keywords: meta.keywords.iter().map(|k| clean(k, 64)).collect(),
        features: meta
            .features
            .iter()
            .map(|c| HasFeature {
                id: c.feature.clone(),
                name: clean(index.feature_name(&c.feature), 64),
                state: c.state,
                os: c.os.clone(),
            })
            .collect(),
    }
}

/// Every feature, in the order of `registry/features.toml`.
pub fn features(index: &Index) -> Vec<FeatureRecord> {
    features_for(index, None)
}

/// The features that apply to apps of `category`, or all of them.
pub fn features_for(index: &Index, category: Option<&str>) -> Vec<FeatureRecord> {
    index
        .features
        .iter()
        .filter(|f| category.is_none_or(|c| f.applies_to_category(Some(c))))
        .map(|f| FeatureRecord {
            id: f.id.clone(),
            name: f.name.clone(),
            aliases: f.aliases.clone(),
            applies_to: f.applies_to.clone(),
            description: f.description.clone(),
            apps: index
                .apps
                .iter()
                .filter(|a| a.meta.features.iter().any(|c| c.feature == f.id && c.state.has()))
                .count(),
        })
        .collect()
}

/// The features worth offering as filters for a category, or for every app
/// with `None`: those at least one app there is known to have, at least in
/// part, most such apps first. `apps` counts only apps in the category, and
/// with `os` only claims that hold on that system.
pub fn offered_features(index: &Index, category: Option<&str>, os: Option<Os>) -> Vec<FeatureRecord> {
    let apps: Vec<&App> = index.apps.iter().filter(|a| in_category(a, category)).collect();
    offered_among(index, category, &apps, os)
}

/// Like [`offered_features`], but for the apps the words `text` find in
/// the category: what is worth pressing next is what those apps have.
/// With no words, the same as [`offered_features`].
pub fn offered_for_search(index: &Index, text: &str, category: Option<&str>, os: Option<Os>) -> Vec<FeatureRecord> {
    if text.trim().is_empty() {
        return offered_features(index, category, os);
    }
    let apps: Vec<&App> = crate::search::search(index, text, os)
        .into_iter()
        .map(|h| h.app)
        .filter(|a| in_category(a, category))
        .collect();
    offered_among(index, category, &apps, os)
}

fn in_category(app: &App, category: Option<&str>) -> bool {
    category.is_none_or(|c| app.manifest.category.as_deref() == Some(c))
}

fn offered_among(index: &Index, category: Option<&str>, apps: &[&App], os: Option<Os>) -> Vec<FeatureRecord> {
    let mut offered: Vec<FeatureRecord> = features_for(index, category)
        .into_iter()
        .map(|mut f| {
            f.apps = apps
                .iter()
                .filter(|a| {
                    a.meta
                        .features
                        .iter()
                        .any(|c| c.feature == f.id && c.state.has() && c.holds_on(os))
                })
                .count();
            f
        })
        .filter(|f| f.apps > 0)
        .collect();
    offered.sort_by_key(|f| std::cmp::Reverse(f.apps));
    offered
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
        feature_evidence: app.meta.features.iter().map(evidence).collect(),
    }
}

fn evidence(c: &Claim) -> FeatureEvidence {
    FeatureEvidence {
        id: c.feature.clone(),
        source: c.source,
        url: c.evidence.clone(),
        quote: c.quote.as_deref().map(|q| clean(q, crate::features::TEXT_MAX)),
        checked: c.checked.clone(),
        note: c.note.as_deref().map(|n| clean(n, crate::features::TEXT_MAX)),
    }
}

pub fn search_result(index: &Index, hit: &Hit) -> SearchResult {
    SearchResult {
        app: record(index, hit.app),
        alternative_to: hit.replaces.as_ref().map(|(name, relation)| Matched {
            name: name.clone(),
            relation: *relation,
        }),
        coverage: None,
    }
}

/// A hit of [`crate::search::find`], with its coverage of the features
/// asked for: those the words named and those needed.
pub fn found_result(index: &Index, hit: &Hit, found: &Found, q: &Query) -> SearchResult {
    let asked = asked(index, found, q);
    SearchResult {
        coverage: (!asked.is_empty()).then(|| coverage(hit.app, &asked, q.os)),
        ..search_result(index, hit)
    }
}

/// The features a search ranks or filters by, each once: those needed,
/// then those the words name.
fn asked<'a>(index: &'a Index, found: &Found<'a>, q: &Query) -> Vec<&'a Feature> {
    let mut asked: Vec<&Feature> = q.need.iter().filter_map(|id| index.feature(id)).collect();
    for f in &found.read {
        if !asked.iter().any(|a| a.id == f.id) {
            asked.push(f);
        }
    }
    asked
}

pub fn coverage(app: &App, features: &[&Feature], os: Option<Os>) -> Coverage {
    let mut c = Coverage::default();
    for f in features {
        let list = match state_of(app, &f.id, os) {
            Some(State::Yes) => &mut c.has,
            Some(State::Partial | State::Plugin) => &mut c.partly,
            Some(State::No) => &mut c.lacks,
            Some(State::Planned) => &mut c.planned,
            None => &mut c.unknown,
        };
        list.push(f.id.clone());
    }
    c
}

pub fn features_asked(index: &Index, found: &Found, q: &Query) -> FeaturesAsked {
    let refs = |ids: &[String]| ids.iter().filter_map(|id| index.feature(id)).map(feature_ref).collect();
    FeaturesAsked {
        read: found.read.iter().map(|f| feature_ref(f)).collect(),
        read_without: found.read_without.iter().map(|f| feature_ref(f)).collect(),
        need: refs(&q.need),
        without: refs(&q.without),
        include_unknown: q.include_unknown,
        unknown_left_out: found.unknown_left_out,
    }
}

fn feature_ref(f: &Feature) -> FeatureRef {
    FeatureRef {
        id: f.id.clone(),
        name: clean(&f.name, 64),
    }
}

/// How search reads `text` as features: the reading it ranks by, made by
/// fixed rules on this machine. No service is called.
pub fn resolve(index: &Index, text: &str) -> Resolution {
    let reading = crate::search::read(index, text);
    let resolved = |named: Vec<crate::features::Named>| {
        named
            .into_iter()
            .map(|n| ResolvedFeature {
                id: n.feature.id.clone(),
                name: clean(&n.feature.name, 64),
                words: n.words,
            })
            .collect()
    };
    Resolution {
        features: resolved(reading.features),
        without: resolved(reading.without),
        other_words: reading.other_words,
    }
}

/// `apps` side by side on `features`, or on every feature any of them has
/// a claim for when `features` is empty, in the order of `features.json`.
pub fn compare(index: &Index, apps: &[&App], features: &[&Feature]) -> Comparison {
    let features: Vec<&Feature> = match features {
        [] => index
            .features
            .iter()
            .filter(|f| apps.iter().any(|a| a.meta.features.iter().any(|c| c.feature == f.id)))
            .collect(),
        some => some.to_vec(),
    };
    Comparison {
        apps: apps
            .iter()
            .map(|a| ComparedApp {
                id: a.id().to_string(),
                name: a.manifest.name.clone(),
                page: app_page(a.id()),
            })
            .collect(),
        features: features
            .iter()
            .map(|f| ComparedFeature {
                id: f.id.clone(),
                name: clean(&f.name, 64),
                cells: apps
                    .iter()
                    .map(|a| {
                        let claim = a.meta.features.iter().find(|c| c.feature == f.id);
                        Cell {
                            app: a.id().to_string(),
                            state: claim.map(|c| c.state),
                            os: claim.map(|c| c.os.clone()).unwrap_or_default(),
                            evidence: claim.map(evidence),
                        }
                    })
                    .collect(),
            })
            .collect(),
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
    fn found_results_say_which_asked_features_each_app_has() {
        let index = crate::search::feature_tests::index();
        let q = Query {
            text: "terminal with gpu".into(),
            need: vec!["splits".into()],
            include_unknown: true,
            ..Query::default()
        };
        let found = crate::search::find(&index, &q);
        let at = |id: &str| found.hits.iter().find(|h| h.app.id() == id).unwrap();
        let wez = found_result(&index, at("wezterm"), &found, &q).coverage.unwrap();
        assert_eq!(wez.has, ["splits", "gpu-rendering"]);
        let rio = found_result(&index, at("rio"), &found, &q).coverage.unwrap();
        assert_eq!(
            (rio.partly.as_slice(), rio.has.as_slice()),
            (&["splits".to_string()][..], &["gpu-rendering".to_string()][..])
        );
        let zellij = found_result(&index, at("zellij"), &found, &q).coverage.unwrap();
        assert_eq!(zellij.unknown, ["splits", "gpu-rendering"]);
        let asked = serde_json::to_value(features_asked(&index, &found, &q)).unwrap();
        assert_eq!(asked["read"][0]["id"], "gpu-rendering");
        assert_eq!(asked["need"][0]["name"], "Split panes");
        let plain = search_result(&index, at("wezterm"));
        assert_eq!(
            serde_json::to_value(plain).unwrap()["coverage"],
            serde_json::Value::Null
        );
    }

    #[test]
    fn resolve_reads_features_and_the_other_words() {
        let index = crate::search::feature_tests::index();
        let r = resolve(&index, "fast terminal with GPU acceleration, splits and no AI");
        let ids: Vec<&str> = r.features.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["gpu-rendering", "splits"]);
        assert_eq!(r.features[0].words, "gpu");
        assert_eq!(r.without[0].id, "ai-assistant");
        assert!(r.other_words.contains(&"terminal".to_string()));
        let r = resolve(&index, "gpu accelerated");
        assert_eq!(
            (r.features[0].id.as_str(), r.features[0].words.as_str()),
            ("gpu-rendering", "gpu accelerated")
        );
    }

    #[test]
    fn compare_shows_unknown_apart_from_no() {
        let index = crate::search::feature_tests::index();
        let apps = [
            index.app("alacritty").unwrap(),
            index.app("wezterm").unwrap(),
            index.app("zellij").unwrap(),
        ];
        let c = compare(&index, &apps, &[]);
        let ids: Vec<&str> = c.features.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["gpu-rendering", "splits", "terminal-images"]);
        let splits = &c.features[1];
        assert_eq!(splits.cells[0].state, Some(State::No));
        assert_eq!(splits.cells[1].state, Some(State::Yes));
        assert_eq!(splits.cells[2].state, None);
        assert!(splits.cells[2].evidence.is_none());
        assert!(splits.cells[1].evidence.as_ref().unwrap().url.starts_with("https://"));
        let only = compare(&index, &apps, &[index.feature("splits").unwrap()]);
        assert_eq!(only.features.len(), 1);
    }

    #[test]
    fn filters_offer_only_features_known_in_the_category() {
        let index = crate::search::feature_tests::index();
        let terminal: Vec<(String, usize)> = offered_features(&index, Some("terminal"), None)
            .into_iter()
            .map(|f| (f.id, f.apps))
            .collect();
        assert!(!terminal.is_empty());
        assert!(terminal.windows(2).all(|w| w[0].1 >= w[1].1), "{terminal:?}");
        for (id, apps) in &terminal {
            let known = index
                .apps
                .iter()
                .filter(|a| a.manifest.category.as_deref() == Some("terminal"))
                .filter(|a| a.meta.features.iter().any(|c| &c.feature == id && c.state.has()))
                .count();
            assert_eq!(*apps, known, "{id}");
        }
        assert!(offered_features(&index, Some("games"), None).is_empty());
        let all = offered_features(&index, None, None);
        assert!(all.len() >= terminal.len() && all.iter().all(|f| f.apps > 0));
    }

    #[test]
    fn search_results_offer_what_the_apps_found_are_known_to_have() {
        let index = crate::search::feature_tests::index();
        let ids =
            |list: Vec<FeatureRecord>| -> Vec<(String, usize)> { list.into_iter().map(|f| (f.id, f.apps)).collect() };
        let found = crate::search::search(&index, "editor", None);
        let offered = ids(offered_for_search(&index, "editor", None, None));
        assert!(!offered.is_empty());
        for (id, apps) in &offered {
            let known = found
                .iter()
                .filter(|h| h.app.meta.features.iter().any(|c| &c.feature == id && c.state.has()))
                .count();
            assert_eq!(*apps, known, "{id} is counted over the apps \"editor\" finds");
        }
        let everywhere = ids(offered_features(&index, None, None));
        assert_ne!(offered, everywhere, "the words narrow what is offered");
        assert_eq!(ids(offered_for_search(&index, "  ", None, None)), everywhere);
        assert!(offered_for_search(&index, "zzzz-no-such-app", None, None).is_empty());
    }

    #[test]
    fn filters_count_only_claims_that_hold_on_the_system() {
        let mut index = crate::search::feature_tests::index();
        let (app, feature) = index
            .apps
            .iter()
            .find_map(|a| {
                a.meta
                    .features
                    .iter()
                    .find(|c| c.state.has())
                    .map(|c| (a.id().to_string(), c.feature.clone()))
            })
            .unwrap();
        let only_here = |index: &Index| {
            index
                .apps
                .iter()
                .filter(|a| a.meta.features.iter().any(|c| c.feature == feature && c.state.has()))
                .count()
                == 1
        };
        for a in &mut index.apps {
            a.meta.features.retain(|c| a.manifest.id == app || c.feature != feature);
        }
        assert!(only_here(&index));
        let claim = index
            .apps
            .iter_mut()
            .find(|a| a.id() == app)
            .unwrap()
            .meta
            .features
            .iter_mut()
            .find(|c| c.feature == feature)
            .unwrap();
        claim.os = vec![Os::Linux];
        let offered = |os| {
            offered_features(&index, None, Some(os))
                .into_iter()
                .any(|f| f.id == feature)
        };
        assert!(offered(Os::Linux));
        assert!(!offered(Os::Macos), "{feature} holds only on Linux");
    }

    #[test]
    fn features_can_be_listed_for_one_category() {
        let index = index();
        assert!(features_for(&index, Some("terminal")).len() <= features(&index).len());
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
