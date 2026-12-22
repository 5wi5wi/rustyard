//! Extra checks on a new project's releases: how its files were made, and
//! whether VirusTotal has scanned them, before they replace the previous ones.

use super::build::same_manifest;
use super::reconcile::{Alerts, compare, release_blocked, with_repo_facts};
use super::release_files::{files, offered_files};
use super::resolve::by_actions;
use super::{review, verified};
use rustyard_core::policy::Policy;
use rustyard_core::registry::App;
use rustyard_core::{github, version, virustotal};
use std::collections::{BTreeMap, BTreeSet};

/// How a new project's offered files were made, weakest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Provenance {
    /// A person uploaded at least one of them.
    Person,
    /// GitHub Actions uploaded every one.
    Actions,
    /// GitHub attests the build of every one.
    Attested,
}

fn provenance(app: &App) -> Option<Provenance> {
    let shas: Vec<String> = offered_files(&app.manifest, &app.meta.assets)
        .iter()
        .filter_map(|f| f.digest.as_deref().and_then(virustotal::sha256_of))
        .map(|sha| sha.to_ascii_lowercase())
        .collect();
    if shas.is_empty() {
        return None;
    }
    let all = |list: &[String]| shas.iter().all(|s| list.contains(s));
    Some(if all(&app.meta.attested) {
        Provenance::Attested
    } else if all(&app.meta.uploaded_by_actions) {
        Provenance::Actions
    } else {
        Provenance::Person
    })
}

/// A new project's new release is held, and the previous one offered, when
/// its files were made less verifiably than the release Rustyard offered
/// before: a hijacked account most easily ships malware by uploading it by
/// hand, outside the project's own release workflow.
pub(super) fn hold_weaker_releases(
    apps: &mut [App],
    before: &BTreeMap<String, App>,
    policy: &Policy,
    alerts: &mut Alerts,
) {
    for app in apps.iter_mut() {
        let Some(prev) = before.get(app.id()) else { continue };
        if !app.new_project() || release_blocked(prev, policy) || same_offer(prev, app) {
            continue;
        }
        let (Some(was), Some(now)) = (provenance(prev), provenance(app)) else {
            continue;
        };
        let fresh = app.meta.latest_version.clone().unwrap_or_default();
        if now >= was || policy.accepts_version(app.id(), &fresh) {
            continue;
        }
        let old = prev.meta.latest_version.clone().unwrap_or_default();
        let (now, was) = (describe(now), describe(was));
        let change = if fresh == old {
            format!("{fresh}'s files are now {now}, but were {was}")
        } else {
            format!("{fresh}'s files were {now}, but {old}'s were {was}")
        };
        alerts.add(
            app.id(),
            format!(
                "Held: {change}. If that is expected, add \
                 `[[accept]] app = \"{}\" version = \"{fresh}\"` to security.toml",
                app.id()
            ),
        );
        alerts.add(
            app.id(),
            format!("Rustyard keeps offering {old} until this is resolved."),
        );
        *app = with_repo_facts(prev, app);
    }
}

/// VirusTotal requests one build may spend on new releases. The free key
/// allows 4 a minute and 500 a day; releases past it wait for a later build.
pub(super) const SCAN_BUDGET: u32 = 72;

/// A new project's new release without the Verified build badge is offered
/// only once VirusTotal has scanned its files: nothing shows they were built
/// from the source the New app check read. A flagged release is held for a
/// maintainer. While one is still being scanned, the newest release between
/// it and the previous entry that VirusTotal already scanned clean is offered,
/// else the previous release, so a project that publishes faster than the
/// daily build still moves forward.
pub(super) fn hold_unscanned_releases(
    apps: &mut Vec<App>,
    before: &BTreeMap<String, App>,
    policy: &Policy,
    alerts: &mut Alerts,
    vt: &mut dyn review::Scanner,
    budget: &mut u32,
    gh: &mut dyn Releases,
) {
    let mut order: Vec<usize> = (0..apps.len()).collect();
    order.sort_by_key(|&i| before.get(apps[i].id()).and_then(|p| p.meta.released_at.clone()));
    let mut left_out = BTreeSet::new();
    for i in order {
        let app = &mut apps[i];
        let prev = before.get(app.id()).filter(|p| !release_blocked(p, policy));
        let fresh = app.meta.latest_version.clone().unwrap_or_default();
        if !app.new_project()
            || app.meta.verified_build == Some(true)
            || prev.is_some_and(|p| same_offer(p, app))
            || policy.accepts_version(app.id(), &fresh)
        {
            continue;
        }
        let Some(prev) = prev else {
            if !scanned_for_listing(app, vt, alerts, budget) {
                left_out.insert(app.id().to_string());
            }
            continue;
        };
        let Scans { flagged, unscanned, .. } = scan_offered(app, vt, budget);
        let old = prev.meta.latest_version.clone().unwrap_or_default();
        if flagged.is_empty() && unscanned.is_empty() {
            continue;
        }
        let releases = app
            .manifest
            .github()
            .map(|(owner, repo)| gh.recent(owner, repo))
            .unwrap_or_else(|| Ok(Vec::new()))
            .unwrap_or_else(|e| {
                println!("{}: recent releases: {e}", app.id());
                Vec::new()
            });
        if !flagged.is_empty() {
            alerts.add(
                app.id(),
                format!(
                    "Held: VirusTotal flags {fresh}'s {}. If that is a mistake, add \
                     `[[accept]] app = \"{}\" version = \"{fresh}\"` to security.toml",
                    flagged.join(", "),
                    app.id()
                ),
            );
            alerts.add(
                app.id(),
                format!("Rustyard keeps offering {old} until this is resolved."),
            );
            *app = kept_with_served_files(prev, app, &releases, policy, alerts, gh);
            continue;
        }
        let waiting = format!("until VirusTotal has scanned {fresh}'s {}", unscanned.join(", "));
        match newest_release_scanned_clean(prev, app, &releases, policy, vt, budget) {
            Some(scanned) => {
                println!(
                    "{}: offering {} {waiting}",
                    app.id(),
                    scanned.meta.latest_version.as_deref().unwrap_or_default()
                );
                *app = scanned;
            }
            None => {
                println!("{}: offering {old} {waiting}", app.id());
                *app = kept_with_served_files(prev, app, &releases, policy, alerts, gh);
            }
        }
    }
    apps.retain(|a| !left_out.contains(a.id()));
}

fn same_offer(prev: &App, fresh: &App) -> bool {
    prev.meta.latest_version == fresh.meta.latest_version
        && (!same_manifest(prev, &fresh.manifest) || verified::same_files(prev, fresh))
}

fn scanned_for_listing(app: &App, vt: &mut dyn review::Scanner, alerts: &mut Alerts, budget: &mut u32) -> bool {
    let id = app.id();
    let version = app.meta.latest_version.as_deref().unwrap_or_default();
    let scans = scan_offered(app, vt, budget);
    if !scans.flagged.is_empty() && !scans.only_defender {
        alerts.add(
            id,
            format!(
                "Held: VirusTotal flags {version}'s {}. If that is a mistake, add \
                 `[[accept]] app = \"{id}\" version = \"{version}\"` to security.toml",
                scans.flagged.join(", ")
            ),
        );
        alerts.add(id, "Left out: there is no previous entry to keep.".into());
        return false;
    }
    if !scans.unscanned.is_empty() {
        println!(
            "{id}: left out until VirusTotal has scanned {version}'s {}",
            scans.unscanned.join(", ")
        );
        return false;
    }
    true
}

struct Scans {
    flagged: Vec<String>,
    only_defender: bool,
    unscanned: Vec<String>,
}

fn scan_offered(app: &App, vt: &mut dyn review::Scanner, budget: &mut u32) -> Scans {
    let mut flagged = Vec::new();
    let mut only_defender = true;
    let mut unscanned = Vec::new();
    for f in review::files(&app.manifest, &app.meta.assets) {
        if *budget == 0 {
            unscanned.push(f.name);
            continue;
        }
        let verdict = review::scan_file(&f, vt, 0).1;
        let requests = if matches!(verdict, review::Verdict::Done(_)) {
            1
        } else {
            2
        };
        *budget = budget.saturating_sub(requests);
        match verdict {
            review::Verdict::Done(scan) if scan.clean() => {}
            review::Verdict::Done(scan) => {
                only_defender &= scan.defender && scan.flagged == 1;
                flagged.push(format!("{} ({} of {} engines)", f.name, scan.flagged, scan.engines));
            }
            review::Verdict::Pending | review::Verdict::Failed(_) => unscanned.push(f.name),
        }
    }
    Scans {
        flagged,
        only_defender,
        unscanned,
    }
}

fn newest_release_scanned_clean(
    prev: &App,
    fresh: &App,
    releases: &[github::Release],
    policy: &Policy,
    vt: &mut dyn review::Scanner,
    budget: &mut u32,
) -> Option<App> {
    let (Some(old), Some(new)) = (
        prev.meta.latest_version.as_deref(),
        fresh.meta.latest_version.as_deref(),
    ) else {
        return None;
    };
    let mut between: Vec<&github::Release> = releases
        .iter()
        .filter(|r| {
            version::compare(&r.tag_name, old).is_gt()
                && version::compare(&r.tag_name, new).is_lt()
                && policy.blocks_version(fresh.id(), &r.tag_name).is_none()
        })
        .collect();
    between.sort_by(|a, b| version::compare(&b.tag_name, &a.tag_name));
    between
        .into_iter()
        .filter_map(|r| entry_for(fresh, r))
        .filter(|a| {
            let tag = a.meta.latest_version.as_deref().unwrap_or_default();
            policy.accepts_version(a.id(), tag)
                || match (provenance(prev), provenance(a)) {
                    (Some(was), Some(now)) => now >= was,
                    _ => true,
                }
        })
        .find(|a| already_scanned_clean(a, vt, budget))
}

fn entry_for(fresh: &App, release: &github::Release) -> Option<App> {
    let found = files(&fresh.manifest, Some(release))
        .inspect_err(|e| println!("{}: {}: {e}", fresh.id(), release.tag_name))
        .ok()?;
    let mut app = fresh.clone();
    app.meta.latest_version = Some(release.tag_name.clone());
    app.meta.released_at.clone_from(&release.published_at);
    app.meta.assets = found.assets;
    app.meta.platforms = found.platforms;
    app.meta.uploaded_by_actions = by_actions(release);
    app.meta.attested = Vec::new();
    app.meta.verified_build = None;
    Some(app)
}

fn already_scanned_clean(app: &App, vt: &mut dyn review::Scanner, budget: &mut u32) -> bool {
    review::files(&app.manifest, &app.meta.assets).iter().all(|f| {
        let Some(sha) = &f.sha256 else { return false };
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        matches!(vt.lookup(sha), Ok(virustotal::Lookup::Done(scan)) if scan.clean())
    })
}

fn kept_with_served_files(
    prev: &App,
    fresh: &App,
    releases: &[github::Release],
    policy: &Policy,
    alerts: &mut Alerts,
    gh: &mut dyn Releases,
) -> App {
    let kept = with_repo_facts(prev, fresh);
    let Some(tag) = kept.meta.latest_version.clone() else {
        return kept;
    };
    let release = match releases.iter().find(|r| r.tag_name == tag) {
        Some(r) => Some(r.clone()),
        None => match kept.manifest.github().map(|(owner, repo)| gh.tagged(owner, repo, &tag)) {
            Some(Ok(r)) => r,
            Some(Err(e)) => {
                println!("{}: {tag}: {e}", kept.id());
                None
            }
            None => None,
        },
    };
    let Some(release) = release else { return kept };
    let served = release.assets();
    let mut now = kept.clone();
    for a in &mut now.meta.assets {
        if let Some(s) = served.iter().find(|s| s.name == a.name) {
            a.clone_from(s);
        }
    }
    let held = compare(&kept, &now, policy).hold;
    if held.is_empty() {
        return now;
    }
    for h in held {
        alerts.add(kept.id(), format!("Held: {h}"));
    }
    kept
}

pub(super) trait Releases {
    fn recent(&mut self, owner: &str, repo: &str) -> Result<Vec<github::Release>, String>;
    fn tagged(&mut self, owner: &str, repo: &str, tag: &str) -> Result<Option<github::Release>, String>;
}

pub(super) struct GitHubReleases;

impl Releases for GitHubReleases {
    fn recent(&mut self, owner: &str, repo: &str) -> Result<Vec<github::Release>, String> {
        github::recent_releases(owner, repo).map_err(|e| e.to_string())
    }
    fn tagged(&mut self, owner: &str, repo: &str, tag: &str) -> Result<Option<github::Release>, String> {
        github::release_by_tag(owner, repo, tag).map_err(|e| e.to_string())
    }
}

fn describe(p: Provenance) -> &'static str {
    match p {
        Provenance::Person => "uploaded by a person",
        Provenance::Actions => "uploaded by GitHub Actions",
        Provenance::Attested => "attested by GitHub",
    }
}

/// Record which offered files of each new project GitHub has a build
/// attestation for. A file the previous index (`before`) has an answer for
/// keeps it, so only new files cost a request.
pub(super) fn check_attestations(
    apps: &mut [App],
    before: &BTreeMap<String, App>,
    policy: &Policy,
    lookup: &mut dyn FnMut(&str, &str, &str) -> Result<bool, String>,
) {
    let seen = |a: &App| -> Vec<(String, bool)> {
        offered_files(&a.manifest, &a.meta.assets)
            .iter()
            .filter_map(|f| f.digest.as_deref().and_then(virustotal::sha256_of))
            .map(|sha| {
                let sha = sha.to_ascii_lowercase();
                let yes = a.meta.attested.contains(&sha);
                (sha, yes)
            })
            .collect()
    };
    let known: BTreeMap<String, bool> = before.values().filter(|a| a.new_project()).flat_map(seen).collect();
    for app in apps.iter_mut() {
        if !app.new_project() {
            app.meta.attested.clear();
            continue;
        }
        let Some((owner, repo)) = app.manifest.github().map(|(o, r)| (o.to_string(), r.to_string())) else {
            continue;
        };
        let mut attested = Vec::new();
        let mut unknown = false;
        for (sha, _) in seen(app) {
            let yes = match known.get(&sha) {
                Some(&yes) => yes,
                None => lookup(&owner, &repo, &sha).unwrap_or_else(|e| {
                    println!("{}: build attestation: {e}", app.id());
                    unknown = true;
                    false
                }),
            };
            if yes && !attested.contains(&sha) {
                attested.push(sha);
            }
        }
        app.meta.attested = attested;
        if unknown && let Some(prev) = before.get(app.id()).filter(|p| !release_blocked(p, policy)) {
            *app = with_repo_facts(prev, app);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{NEW, OLD, SHA, TAR, new_project, release};

    fn attest(apps: &mut [App], before: &BTreeMap<String, App>, answer: bool) -> u32 {
        let mut asked = 0;
        check_attestations(apps, before, &Policy::default(), &mut |owner, repo, sha| {
            assert_eq!((owner, repo, sha), ("a", "tool", SHA));
            asked += 1;
            Ok(answer)
        });
        asked
    }

    #[test]
    fn new_projects_record_attested_files_and_reuse_the_answer() {
        let mut apps = [new_project(&[TAR])];
        assert_eq!(attest(&mut apps, &BTreeMap::new(), true), 1);
        assert_eq!(apps[0].meta.attested, [SHA]);

        let before = BTreeMap::from([("tool".to_string(), apps[0].clone())]);
        let mut again = [new_project(&[TAR])];
        assert_eq!(attest(&mut again, &before, false), 0);
        assert_eq!(again[0].meta.attested, [SHA]);
    }

    #[test]
    fn a_failed_attestation_lookup_keeps_the_previous_release() {
        let prev = new_project(&[TAR]);
        let before = BTreeMap::from([("tool".to_string(), prev.clone())]);
        let mut fresh = prev.clone();
        fresh.meta.latest_version = Some("v2".into());
        fresh.meta.assets[0].digest = Some(format!("sha256:{}", sha_of(2)));
        let mut apps = [fresh];
        check_attestations(&mut apps, &before, &Policy::default(), &mut |_, _, _| {
            Err("HTTP 502".into())
        });
        assert_eq!(apps[0], prev);
    }

    #[test]
    fn a_release_uploaded_by_hand_after_one_from_actions_is_held() {
        let mut prev = new_project(&[TAR]);
        prev.meta.uploaded_by_actions = vec![SHA.into()];
        let before = BTreeMap::from([("tool".to_string(), prev)]);
        let mut fresh = new_project(&[TAR]);
        fresh.meta.latest_version = Some("v2".into());
        let mut alerts = Alerts::default();

        let mut apps = [fresh.clone()];
        hold_weaker_releases(&mut apps, &before, &Policy::default(), &mut alerts);
        assert_eq!(apps[0].meta.latest_version.as_deref(), Some("v1"));
        assert!(alerts.0["tool"][0].starts_with("Held: v2's files were uploaded by a person"));

        let accepted = Policy::parse("[[accept]]\napp = \"tool\"\nversion = \"v2\"\n").unwrap();
        let mut apps = [fresh.clone()];
        hold_weaker_releases(&mut apps, &before, &accepted, &mut Alerts::default());
        assert_eq!(apps[0].meta.latest_version.as_deref(), Some("v2"));

        fresh.meta.uploaded_by_actions = vec![SHA.into()];
        let mut apps = [fresh];
        hold_weaker_releases(&mut apps, &before, &Policy::default(), &mut Alerts::default());
        assert_eq!(apps[0].meta.latest_version.as_deref(), Some("v2"));
    }

    #[test]
    fn a_file_added_by_hand_to_a_release_from_actions_is_held() {
        let mut prev = new_project(&[TAR]);
        prev.meta.uploaded_by_actions = vec![SHA.into()];
        let before = BTreeMap::from([("tool".to_string(), prev.clone())]);
        let mut fresh = prev.clone();
        fresh.meta.assets[0].name = "tool-x86_64-linux.tar.gz".into();
        fresh.meta.assets[0].digest = Some(format!("sha256:{}", sha_of(2)));
        let mut alerts = Alerts::default();
        let mut apps = [fresh];
        hold_weaker_releases(&mut apps, &before, &Policy::default(), &mut alerts);
        assert_eq!(apps[0].meta.assets, prev.meta.assets);
        assert!(alerts.0["tool"][0].starts_with("Held: v1's files are now uploaded by a person"));
    }

    #[test]
    fn a_bot_other_than_actions_does_not_count_as_actions() {
        let mut r = published("v1", &sha_of(1));
        let mut upload = |login: &str| {
            r.assets[0].uploader = Some(github::Account {
                login: login.into(),
                kind: "Bot".into(),
                created_at: None,
                public_repos: None,
                followers: None,
            });
            by_actions(&r)
        };
        assert_eq!(upload("github-actions[bot]"), [sha_of(1)]);
        assert!(upload("someones-app[bot]").is_empty());
    }

    struct Vt(virustotal::Lookup);

    impl review::Scanner for Vt {
        fn lookup(&mut self, _: &str) -> Result<virustotal::Lookup, String> {
            Ok(self.0.clone())
        }
        fn download(&mut self, _: &str) -> Result<Vec<u8>, String> {
            Ok(b"file".to_vec())
        }
        fn upload(&mut self, _: &str, _: &[u8]) -> Result<(), String> {
            Ok(())
        }
        fn wait(&mut self) {}
    }

    fn scanned(answer: virustotal::Lookup, verified: Option<bool>, budget: u32) -> (App, Alerts) {
        let before = BTreeMap::from([("tool".to_string(), new_project(&[TAR]))]);
        let mut fresh = new_project(&[TAR]);
        fresh.meta.latest_version = Some("v2".into());
        fresh.meta.verified_build = verified;
        let mut apps = vec![fresh];
        let mut alerts = Alerts::default();
        let mut budget = budget;
        hold_unscanned_releases(
            &mut apps,
            &before,
            &Policy::default(),
            &mut alerts,
            &mut Vt(answer),
            &mut budget,
            &mut Gh(Vec::new()),
        );
        (apps.remove(0), alerts)
    }

    struct Gh(Vec<github::Release>);

    impl Releases for Gh {
        fn recent(&mut self, _: &str, _: &str) -> Result<Vec<github::Release>, String> {
            Ok(self.0.clone())
        }
        fn tagged(&mut self, _: &str, _: &str, tag: &str) -> Result<Option<github::Release>, String> {
            Ok(self.0.iter().find(|r| r.tag_name == tag).cloned())
        }
    }

    struct VtBySha(BTreeMap<String, virustotal::Lookup>);

    impl review::Scanner for VtBySha {
        fn lookup(&mut self, sha: &str) -> Result<virustotal::Lookup, String> {
            Ok(self.0.get(sha).cloned().unwrap_or(virustotal::Lookup::Unknown))
        }
        fn download(&mut self, _: &str) -> Result<Vec<u8>, String> {
            Ok(b"file".to_vec())
        }
        fn upload(&mut self, _: &str, _: &[u8]) -> Result<(), String> {
            Ok(())
        }
        fn wait(&mut self) {}
    }

    fn sha_of(n: u32) -> String {
        format!("{n:064x}")
    }

    fn published(tag: &str, sha: &str) -> github::Release {
        let mut r = release(tag, NEW);
        r.assets[0].digest = Some(format!("sha256:{sha}"));
        r
    }

    fn clean(sha: &str) -> virustotal::Lookup {
        virustotal::Lookup::Done(virustotal::Scan {
            sha256: sha.into(),
            flagged: 0,
            engines: 60,
            defender: false,
            flagged_by: Vec::new(),
        })
    }

    fn hold_with(before: &App, fresh: App, vt: &mut VtBySha, gh: &mut Gh, policy: &Policy) -> (App, Alerts) {
        let before = BTreeMap::from([("tool".to_string(), before.clone())]);
        let mut apps = vec![fresh];
        let mut alerts = Alerts::default();
        hold_unscanned_releases(
            &mut apps,
            &before,
            policy,
            &mut alerts,
            vt,
            &mut SCAN_BUDGET.clone(),
            gh,
        );
        (apps.remove(0), alerts)
    }

    fn first_listing(answer: virustotal::Lookup, policy: &Policy, before: &BTreeMap<String, App>) -> (bool, Alerts) {
        let mut fresh = new_project(&[TAR]);
        fresh.meta.latest_version = Some("v2".into());
        let mut apps = vec![fresh];
        let mut alerts = Alerts::default();
        hold_unscanned_releases(
            &mut apps,
            before,
            policy,
            &mut alerts,
            &mut Vt(answer),
            &mut SCAN_BUDGET.clone(),
            &mut Gh(Vec::new()),
        );
        (!apps.is_empty(), alerts)
    }

    fn flagged_by(defender: bool, flagged: u32) -> virustotal::Lookup {
        virustotal::Lookup::Done(virustotal::Scan {
            sha256: SHA.into(),
            flagged,
            engines: 60,
            defender,
            flagged_by: Vec::new(),
        })
    }

    #[test]
    fn a_new_app_is_listed_once_its_release_is_scanned_clean() {
        let none = BTreeMap::new();
        let policy = Policy::default();
        assert!(first_listing(clean(SHA), &policy, &none).0);

        let (listed, alerts) = first_listing(virustotal::Lookup::Unknown, &policy, &none);
        assert!(!listed);
        assert!(alerts.0.is_empty(), "{:?}", alerts.0);

        let (listed, alerts) = first_listing(flagged_by(true, 5), &policy, &none);
        assert!(!listed);
        assert!(alerts.0["tool"][1].starts_with("Left out"), "{:?}", alerts.0);

        let accepted = Policy::parse("[[accept]]\napp = \"tool\"\nversion = \"v2\"\n").unwrap();
        assert!(first_listing(flagged_by(true, 5), &accepted, &none).0);
    }

    #[test]
    fn a_new_app_only_defender_flags_was_already_decided_by_a_maintainer() {
        let (listed, alerts) = first_listing(flagged_by(true, 1), &Policy::default(), &BTreeMap::new());
        assert!(listed);
        assert!(alerts.0.is_empty(), "{:?}", alerts.0);
    }

    #[test]
    fn a_blocked_previous_release_is_not_offered_while_the_next_is_scanned() {
        let before = BTreeMap::from([("tool".to_string(), new_project(&[TAR]))]);
        let policy =
            Policy::parse("[[block]]\napp = \"tool\"\nversions = [\"v1\"]\nreason = \"x\"\ndate = \"2026-12-17\"\n")
                .unwrap();
        assert!(!first_listing(virustotal::Lookup::Unknown, &policy, &before).0);
    }

    #[test]
    fn a_file_added_to_an_offered_release_waits_for_a_scan() {
        let prev = new_project(&[TAR]);
        let mut fresh = prev.clone();
        fresh.meta.assets[0].name = "tool-x86_64-linux.tar.gz".into();
        fresh.meta.assets[0].digest = Some(format!("sha256:{}", sha_of(2)));
        let mut gh = Gh(Vec::new());
        let mut vt = VtBySha(BTreeMap::new());
        let (app, _) = hold_with(&prev, fresh.clone(), &mut vt, &mut gh, &Policy::default());
        assert_eq!(app.meta.assets, prev.meta.assets);

        vt.0.insert(sha_of(2), clean(&sha_of(2)));
        let (app, _) = hold_with(&prev, fresh.clone(), &mut vt, &mut gh, &Policy::default());
        assert_eq!(app.meta.assets, fresh.meta.assets);
    }

    #[test]
    fn a_changed_manifest_offers_other_files_of_the_same_release_at_once() {
        let prev = new_project(&[TAR]);
        let mut fresh = prev.clone();
        fresh.manifest.name = "Tool".into();
        fresh.meta.assets[0].digest = Some(format!("sha256:{}", sha_of(2)));
        let (app, _) = hold_with(
            &prev,
            fresh.clone(),
            &mut VtBySha(BTreeMap::new()),
            &mut Gh(Vec::new()),
            &Policy::default(),
        );
        assert_eq!(app, fresh);
    }

    #[test]
    fn the_app_waiting_longest_is_scanned_first() {
        let entry = |id: &str, released: &str, version: &str| {
            let mut a = new_project(&[TAR]);
            a.manifest.id = id.into();
            a.meta.released_at = Some(released.into());
            a.meta.latest_version = Some(version.into());
            a
        };
        let before: BTreeMap<String, App> = [entry("aa", NEW, "v1"), entry("zz", OLD, "v1")]
            .into_iter()
            .map(|a| (a.id().to_string(), a))
            .collect();
        let mut apps = vec![entry("aa", NEW, "v2"), entry("zz", NEW, "v2")];
        hold_unscanned_releases(
            &mut apps,
            &before,
            &Policy::default(),
            &mut Alerts::default(),
            &mut Vt(clean(SHA)),
            &mut 1,
            &mut Gh(Vec::new()),
        );
        let offered: Vec<_> = apps.iter().map(|a| a.meta.latest_version.as_deref().unwrap()).collect();
        assert_eq!(offered, ["v1", "v2"]);
    }

    #[test]
    fn a_project_releasing_every_day_moves_to_the_newest_release_already_scanned() {
        let mut offered = new_project(&[TAR]);
        offered.meta.assets = files(&offered.manifest, Some(&published("v1", &sha_of(1))))
            .unwrap()
            .assets;
        let mut vt = VtBySha(BTreeMap::from([(sha_of(1), clean(&sha_of(1)))]));
        let mut gh = Gh(vec![published("v1", &sha_of(1))]);
        for run in 2..6 {
            let tag = format!("v{run}");
            gh.0.insert(0, published(&tag, &sha_of(run)));
            let mut fresh = offered.clone();
            fresh.meta.latest_version = Some(tag.clone());
            fresh.meta.assets = files(&fresh.manifest, Some(&gh.0[0])).unwrap().assets;
            let (app, alerts) = hold_with(&offered, fresh, &mut vt, &mut gh, &Policy::default());
            assert!(alerts.0.is_empty(), "{:?}", alerts.0);
            let expected = if run == 2 {
                "v1".to_string()
            } else {
                format!("v{}", run - 1)
            };
            assert_eq!(app.meta.latest_version.as_deref(), Some(expected.as_str()), "run {run}");
            let sha = format!("sha256:{}", sha_of(if run == 2 { 1 } else { run - 1 }));
            assert_eq!(app.meta.assets[0].digest.as_deref(), Some(sha.as_str()));
            vt.0.insert(sha_of(run), clean(&sha_of(run)));
            offered = app;
        }
    }

    #[test]
    fn a_kept_release_takes_the_files_github_serves_once_accepted() {
        let prev = new_project(&[TAR]);
        let mut fresh = new_project(&[TAR]);
        fresh.meta.latest_version = Some("v2".into());
        fresh.meta.assets[0].digest = Some(format!("sha256:{}", sha_of(2)));
        let mut gh = Gh(vec![published("v2", &sha_of(2)), published("v1", &sha_of(7))]);

        let (app, alerts) = hold_with(
            &prev,
            fresh.clone(),
            &mut VtBySha(BTreeMap::new()),
            &mut gh,
            &Policy::default(),
        );
        assert_eq!(app.meta.latest_version.as_deref(), Some("v1"));
        assert_eq!(app.meta.assets[0].digest, prev.meta.assets[0].digest);
        assert!(alerts.0["tool"][0].starts_with("Held: v1: the file"), "{:?}", alerts.0);

        let accepted = Policy::parse(&format!("[[accept]]\napp = \"tool\"\nsha256 = [\"{}\"]\n", sha_of(7))).unwrap();
        let (app, alerts) = hold_with(&prev, fresh, &mut VtBySha(BTreeMap::new()), &mut gh, &accepted);
        assert_eq!(app.meta.latest_version.as_deref(), Some("v1"));
        let served = format!("sha256:{}", sha_of(7));
        assert_eq!(app.meta.assets[0].digest.as_deref(), Some(served.as_str()));
        assert_eq!(app.meta.assets[0].url, "https://example.com/v1.tar.gz");
        assert!(alerts.0.is_empty(), "{:?}", alerts.0);
    }

    #[test]
    fn a_new_release_without_a_verified_build_waits_for_a_clean_scan() {
        let scan = |defender: bool| {
            virustotal::Lookup::Done(virustotal::Scan {
                sha256: SHA.into(),
                flagged: u32::from(defender),
                engines: 60,
                defender,
                flagged_by: Vec::new(),
            })
        };
        let version = |(app, _): &(App, Alerts)| app.meta.latest_version.clone().unwrap();
        assert_eq!(version(&scanned(scan(false), Some(false), 9)), "v2");
        assert_eq!(version(&scanned(scan(true), Some(true), 9)), "v2");

        let (app, alerts) = scanned(scan(true), Some(false), 9);
        assert_eq!(app.meta.latest_version.as_deref(), Some("v1"));
        assert!(
            alerts.0["tool"][0].starts_with("Held: VirusTotal flags v2's"),
            "{:?}",
            alerts.0
        );

        for (answer, budget) in [(virustotal::Lookup::Unknown, 9), (scan(false), 0)] {
            let (app, alerts) = scanned(answer, None, budget);
            assert_eq!(app.meta.latest_version.as_deref(), Some("v1"));
            assert!(alerts.0.is_empty(), "a scan that has not finished opens no issue");
        }
    }

    #[test]
    fn established_projects_are_not_looked_up() {
        let mut apps = [new_project(&[TAR])];
        apps[0].meta.new_project = false;
        apps[0].meta.attested = vec![SHA.into()];
        assert_eq!(attest(&mut apps, &BTreeMap::new(), true), 0);
        assert!(apps[0].meta.attested.is_empty());
    }
}
