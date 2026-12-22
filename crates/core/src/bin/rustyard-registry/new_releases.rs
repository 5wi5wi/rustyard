//! Finds the applications whose release changed since the published index,
//! so a build between the daily full ones looks up only those.

use rustyard_core::github::{self, LatestRelease};
use rustyard_core::policy::{rfc3339, unix_time};
use rustyard_core::registry::App;
use std::collections::BTreeSet;

/// GitHub answers about this many repositories well within its time limit.
const BATCH: usize = 50;

/// Projects often publish a release and upload its files one by one. One
/// that changed more recently than this waits for the next build.
const SETTLE_SECS: u64 = 30 * 60;

/// How long before the published index was written a change may have been
/// missed: it was settling, or came while that build was running.
const OVERLAP_SECS: u64 = 2 * SETTLE_SECS;

/// Ids of the applications in `previous`, written at `generated_at`, that have a
/// release to look up. Without an answer from GitHub there are none: the
/// next build asks again, and the full build does not depend on this.
pub(super) fn with_new_releases(previous: &[App], generated_at: &str, now: u64) -> BTreeSet<String> {
    find(previous, generated_at, now, github::latest_releases)
}

fn find(
    previous: &[App],
    generated_at: &str,
    now: u64,
    ask: impl Fn(&[(&str, &str)]) -> rustyard_core::Result<Vec<Option<LatestRelease>>>,
) -> BTreeSet<String> {
    let settled = rfc3339(now.saturating_sub(SETTLE_SECS));
    let written = unix_time(generated_at).and_then(|t| u64::try_from(t).ok()).unwrap_or(0);
    let seen = rfc3339(written.saturating_sub(OVERLAP_SECS));
    let apps: Vec<(&App, (&str, &str))> = previous
        .iter()
        .filter_map(|a| Some((a, a.manifest.github()?)))
        .collect();
    let mut found = BTreeSet::new();
    for batch in apps.chunks(BATCH) {
        let repos: Vec<(&str, &str)> = batch.iter().map(|(_, repo)| *repo).collect();
        let releases = match ask(&repos) {
            Ok(r) => r,
            Err(e) => {
                println!(
                    "::warning::New releases not looked for in {} repositories: {e}",
                    repos.len()
                );
                continue;
            }
        };
        for ((app, _), release) in batch.iter().zip(releases) {
            let Some(release) = release.filter(|r| r.changed_at <= settled) else {
                continue;
            };
            let offered = app.meta.latest_version.as_deref() == Some(release.tag.as_str());
            if !offered || release.changed_at > seen {
                found.insert(app.id().to_string());
            }
        }
    }
    println!("{} applications have a new or changed release", found.len());
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::app;

    const NOW: &str = "2026-12-22T12:00:00Z";
    const INDEX: &str = "2026-12-22T06:00:00Z";

    fn found(offered: &str, tag: &str, changed_at: &str) -> bool {
        let ask = |repos: &[(&str, &str)]| {
            assert_eq!(repos, [("a", "tool")]);
            Ok(vec![Some(LatestRelease {
                tag: tag.into(),
                changed_at: changed_at.into(),
            })])
        };
        let now = unix_time(NOW).unwrap() as u64;
        !find(&[app(offered, None, None, &[])], INDEX, now, ask).is_empty()
    }

    #[test]
    fn a_release_the_index_does_not_offer_is_looked_up() {
        assert!(found("v1", "v2", "2026-12-22T09:00:00Z"));
        assert!(
            found("v1", "v2", "2026-12-20T09:00:00Z"),
            "also when an earlier build missed it"
        );
        assert!(!found("v1", "v1", "2026-12-20T09:00:00Z"));
    }

    #[test]
    fn a_release_still_being_uploaded_waits() {
        assert!(!found("v1", "v2", "2026-12-22T11:45:00Z"));
        assert!(found("v1", "v2", "2026-12-22T11:15:00Z"));
    }

    #[test]
    fn files_added_to_the_offered_release_are_looked_up() {
        assert!(found("v1", "v1", "2026-12-22T09:00:00Z"));
        assert!(
            found("v1", "v1", "2026-12-22T05:45:00Z"),
            "still settling at the last build"
        );
        assert!(!found("v1", "v1", "2026-12-22T04:00:00Z"));
    }

    #[test]
    fn no_answer_leaves_the_index_as_it_is() {
        let ask = |_: &[(&str, &str)]| Err(rustyard_core::Error::new("rate limit"));
        assert!(find(&[app("v1", None, None, &[])], INDEX, 1_797_940_800, ask).is_empty());
        let gone = |_: &[(&str, &str)]| Ok(vec![None]);
        assert!(find(&[app("v1", None, None, &[])], INDEX, 1_797_940_800, gone).is_empty());
    }

    #[test]
    fn every_application_is_asked_about_in_batches() {
        let apps: Vec<App> = (0..BATCH + 1)
            .map(|i| {
                let mut a = app("v1", None, None, &[]);
                a.manifest.id = format!("tool-{i}");
                a
            })
            .collect();
        let ask = |repos: &[(&str, &str)]| {
            assert!(repos.len() <= BATCH);
            Ok(vec![
                Some(LatestRelease {
                    tag: "v2".into(),
                    changed_at: "2026-12-22T09:00:00Z".into(),
                });
                repos.len()
            ])
        };
        let now = unix_time(NOW).unwrap() as u64;
        assert_eq!(find(&apps, INDEX, now, ask).len(), BATCH + 1);
    }
}
