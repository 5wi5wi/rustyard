//! Serious known vulnerabilities in the crates each app's offered release
//! uses: its `Cargo.lock` at the release tag, against the RustSec advisory
//! database that cargo-deny and cargo-audit read.
//!
//! Most apps use some crate with a recent advisory (in December 2026, 405 of
//! 489), so that alone tells people nothing. An advisory counts only when it
//! is serious (CVSS: reachable over the network, with high impact on
//! confidentiality or integrity) and was public at least [`GRACE_DAYS`]
//! before the release came out: the project shipped it after it had time
//! to update.

use super::Resolved;
use rustyard_core::registry::{Advisory, App};
use semver::{Version, VersionReq};
use std::collections::{BTreeMap, HashMap};
use std::io::Read;

const DB_URL: &str = "https://github.com/rustsec/advisory-db/archive/refs/heads/main.tar.gz";
const DB_MAX_BYTES: u64 = 64 * 1024 * 1024;
pub const GRACE_DAYS: i64 = 90;

struct Entry {
    id: String,
    /// Days since the Unix epoch.
    published: i64,
    patched: Vec<VersionReq>,
    unaffected: Vec<VersionReq>,
}

#[derive(Default)]
pub struct Db {
    by_crate: HashMap<String, Vec<Entry>>,
}

impl Db {
    pub fn download() -> Result<Db, String> {
        let bytes = rustyard_core::net::get_bytes(DB_URL, DB_MAX_BYTES).map_err(|e| e.to_string())?;
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes.as_slice()));
        let mut files = Vec::new();
        for entry in archive.entries().map_err(|e| e.to_string())? {
            let mut entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path().map_err(|e| e.to_string())?.to_string_lossy().into_owned();
            if !path.contains("/crates/") || !path.ends_with(".md") {
                continue;
            }
            let mut text = String::new();
            if entry.read_to_string(&mut text).is_ok() {
                files.push(text);
            }
        }
        let db = Db::parse(files.iter().map(String::as_str));
        if db.by_crate.is_empty() {
            return Err("the advisory database has no advisories".into());
        }
        Ok(db)
    }

    /// Advisory files: Markdown that starts with a TOML block.
    pub fn parse<'a>(files: impl Iterator<Item = &'a str>) -> Db {
        let mut db = Db::default();
        for text in files {
            let Some(front) = text
                .strip_prefix("```toml")
                .and_then(|rest| rest.split_once("\n```"))
                .map(|(toml, _)| toml)
            else {
                continue;
            };
            let Ok(v) = toml::from_str::<toml::Table>(front) else {
                continue;
            };
            let Some(adv) = v.get("advisory").and_then(|a| a.as_table()) else {
                continue;
            };
            if adv.contains_key("informational") || adv.contains_key("withdrawn") {
                continue;
            }
            let serious = adv.get("cvss").and_then(|c| c.as_str()).is_some_and(serious);
            let published = adv.get("date").and_then(|d| d.as_str()).and_then(days);
            let Some(published) = published.filter(|_| serious) else {
                continue;
            };
            let (Some(id), Some(krate)) = (
                adv.get("id").and_then(|i| i.as_str()),
                adv.get("package").and_then(|p| p.as_str()),
            ) else {
                continue;
            };
            let reqs = |key: &str| -> Vec<VersionReq> {
                v.get("versions")
                    .and_then(|vs| vs.get(key))
                    .and_then(|l| l.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|r| r.as_str())
                    .filter_map(|r| VersionReq::parse(r).ok())
                    .collect()
            };
            db.by_crate.entry(krate.to_string()).or_default().push(Entry {
                id: id.to_string(),
                published,
                patched: reqs("patched"),
                unaffected: reqs("unaffected"),
            });
        }
        db
    }

    /// The advisories for each crates.io package in `lock`, a `Cargo.lock`
    /// of a release that came out on `released` (`YYYY-MM-DD…`).
    pub fn check(&self, lock: &str, released: &str) -> Vec<Advisory> {
        let Some(released) = days(released) else {
            return Vec::new();
        };
        let Ok(v) = toml::from_str::<toml::Table>(lock) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for p in v.get("package").and_then(|p| p.as_array()).into_iter().flatten() {
            let from_crates_io = p
                .get("source")
                .and_then(|s| s.as_str())
                .is_some_and(|s| s.contains("crates.io-index") || s.contains("index.crates.io"));
            let (Some(name), Some(version)) = (
                p.get("name").and_then(|n| n.as_str()),
                p.get("version").and_then(|n| n.as_str()),
            ) else {
                continue;
            };
            let Ok(parsed) = Version::parse(version) else { continue };
            if !from_crates_io {
                continue;
            }
            let known = |e: &&Entry| e.published + GRACE_DAYS <= released;
            for e in self.by_crate.get(name).into_iter().flatten().filter(known) {
                let safe = e.patched.iter().chain(&e.unaffected).any(|r| r.matches(&parsed));
                let advisory = Advisory {
                    id: e.id.clone(),
                    krate: name.to_string(),
                    version: version.to_string(),
                };
                if !safe && !found.contains(&advisory) {
                    found.push(advisory);
                }
            }
        }
        found.sort_by(|a, b| (&a.krate, &a.id).cmp(&(&b.krate, &b.id)));
        found
    }
}

/// A CVSS vector for a flaw reachable over the network that can expose or
/// change data.
fn serious(vector: &str) -> bool {
    let part = |key: &str| vector.split('/').find_map(|p| p.strip_prefix(key));
    let high = |keys: [&str; 4]| keys.iter().any(|k| part(k) == Some("H"));
    part("AV:") == Some("N") && high(["C:", "I:", "VC:", "VI:"])
}

/// Days since the Unix epoch for a date that starts `YYYY-MM-DD`.
fn days(date: &str) -> Option<i64> {
    let date = date.get(..10)?;
    let mut parts = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    // Days-from-civil (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

pub trait Locks {
    /// The repository's root `Cargo.lock` at `tag`; `None` when it has none.
    fn cargo_lock(&mut self, owner: &str, repo: &str, tag: &str) -> Result<Option<String>, String>;
}

pub struct GitHub;

impl Locks for GitHub {
    fn cargo_lock(&mut self, owner: &str, repo: &str, tag: &str) -> Result<Option<String>, String> {
        rustyard_core::github::raw_file(owner, repo, tag, "Cargo.lock").map_err(|e| e.to_string())
    }
}

/// Set `advisories` on each looked-up app. Without the database, or when
/// its `Cargo.lock` cannot be read, an app keeps what it had for the same
/// release.
pub fn mark(resolved: &mut [Resolved], before: &BTreeMap<String, App>, db: Option<&Db>, locks: &mut dyn Locks) {
    for r in resolved {
        let app = &mut r.app;
        let kept = || {
            before
                .get(app.id())
                .filter(|prev| prev.meta.latest_version == app.meta.latest_version)
                .map(|prev| prev.meta.advisories.clone())
                .unwrap_or_default()
        };
        let lock = match (db, app.manifest.github(), app.meta.latest_version.as_deref()) {
            (Some(_), Some((owner, repo)), Some(tag)) => locks.cargo_lock(owner, repo, tag),
            _ => Ok(None),
        };
        let today = rustyard_core::policy::rfc3339(rustyard_core::policy::now_secs());
        let released = app.meta.released_at.clone().unwrap_or(today);
        app.meta.advisories = match (db, lock) {
            (Some(db), Ok(Some(lock))) => db.check(&lock, &released),
            (Some(_), Ok(None)) => Vec::new(),
            _ => kept(),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustyard_core::manifest::Manifest;
    use rustyard_core::registry::Meta;

    const RINGBUF: &str = "```toml
[advisory]
id = \"RUSTSEC-2026-0293\"
package = \"ringbuf\"
date = \"2026-08-01\"
cvss = \"CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:N/A:N\"

[versions]
patched = [\">= 0.5.2\"]
unaffected = [\"< 0.3.0\"]
```

# Out-of-bounds write
";
    const UNMAINTAINED: &str = "```toml
[advisory]
id = \"RUSTSEC-2024-0375\"
package = \"atty\"
informational = \"unmaintained\"

[versions]
patched = []
```
";
    const WITHDRAWN: &str = "```toml
[advisory]
id = \"RUSTSEC-2020-0001\"
package = \"ringbuf\"
withdrawn = \"2020-02-01\"

[versions]
patched = []
```
";

    fn lock(packages: &[(&str, &str, bool)]) -> String {
        let mut s = String::from("version = 4\n");
        for (name, version, crates_io) in packages {
            s.push_str(&format!("\n[[package]]\nname = \"{name}\"\nversion = \"{version}\"\n"));
            if *crates_io {
                s.push_str("source = \"registry+https://github.com/rust-lang/crates.io-index\"\n");
            }
        }
        s
    }

    const LOCAL_ONLY: &str = "```toml
[advisory]
id = \"RUSTSEC-2026-0001\"
package = \"ringbuf\"
date = \"2026-01-01\"
cvss = \"CVSS:3.1/AV:L/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H\"

[versions]
patched = []
```
";
    const LATER: &str = "2026-11-01";

    fn db() -> Db {
        Db::parse([RINGBUF, UNMAINTAINED, WITHDRAWN, LOCAL_ONLY].into_iter())
    }

    #[test]
    fn an_affected_version_from_crates_io_is_found() {
        let found = db().check(&lock(&[("ringbuf", "0.4.8", true), ("atty", "0.2.14", true)]), LATER);
        assert_eq!(
            found,
            [Advisory {
                id: "RUSTSEC-2026-0293".into(),
                krate: "ringbuf".into(),
                version: "0.4.8".into()
            }]
        );
    }

    #[test]
    fn a_release_soon_after_the_advisory_is_not_counted() {
        let vulnerable = lock(&[("ringbuf", "0.4.8", true)]);
        assert!(db().check(&vulnerable, "2026-10-29T10:00:00Z").is_empty());
        assert_eq!(db().check(&vulnerable, "2026-10-30T10:00:00Z").len(), 1);
    }

    #[test]
    fn only_a_network_flaw_with_high_impact_on_data_is_serious() {
        assert!(serious("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:N/I:H/A:N"));
        assert!(serious(
            "CVSS:4.0/AV:N/AC:L/AT:N/PR:N/UI:N/VC:H/VI:N/VA:N/SC:N/SI:N/SA:N"
        ));
        assert!(!serious("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:L/I:L/A:H"));
        assert!(!serious("CVSS:3.1/AV:L/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"));
    }

    #[test]
    fn days_count_from_the_epoch() {
        assert_eq!(days("1970-01-01"), Some(0));
        assert_eq!(days("2026-12-20T09:00:00Z"), Some(20_807));
        assert_eq!(days("2026-13"), None);
    }

    #[test]
    fn patched_unaffected_and_local_crates_are_not() {
        let db = db();
        assert!(db.check(&lock(&[("ringbuf", "0.5.2", true)]), LATER).is_empty());
        assert!(db.check(&lock(&[("ringbuf", "0.2.9", true)]), LATER).is_empty());
        assert!(db.check(&lock(&[("ringbuf", "0.4.8", false)]), LATER).is_empty());
        assert!(db.check("not toml [", LATER).is_empty());
    }

    struct Fake(Result<Option<String>, String>);

    impl Locks for Fake {
        fn cargo_lock(&mut self, _: &str, _: &str, _: &str) -> Result<Option<String>, String> {
            self.0.clone()
        }
    }

    fn resolved(version: &str) -> Resolved {
        let manifest = Manifest::parse(
            "name = \"tool\"\nrepository = \"https://github.com/a/tool\"\nalternatives_to = [\"grep\"]\ncategory = \"terminal\"\n",
            "tool",
        )
        .unwrap();
        Resolved {
            app: App {
                manifest,
                meta: Meta {
                    latest_version: Some(version.into()),
                    released_at: Some(LATER.into()),
                    ..Meta::default()
                },
            },
            report: Vec::new(),
            warn: Vec::new(),
            funding_unknown: false,
            by_actions: Vec::new(),
            default_branch: "main".into(),
        }
    }

    fn run(version: &str, before: &[App], db: Option<&Db>, lock: Result<Option<String>, String>) -> Vec<Advisory> {
        let before = before.iter().map(|a| (a.id().to_string(), a.clone())).collect();
        let mut r = resolved(version);
        mark(std::slice::from_mut(&mut r), &before, db, &mut Fake(lock));
        r.app.meta.advisories
    }

    #[test]
    fn a_release_is_checked_and_keeps_its_answer_when_it_cannot_be() {
        let db = db();
        let vulnerable = Ok(Some(lock(&[("ringbuf", "0.4.8", true)])));
        let found = run("v1", &[], Some(&db), vulnerable);
        assert_eq!(found.len(), 1);
        let mut prev = resolved("v1").app;
        prev.meta.advisories = found.clone();
        assert_eq!(run("v1", &[prev.clone()], None, Ok(None)), found);
        assert_eq!(run("v1", &[prev.clone()], Some(&db), Err("HTTP 500".into())), found);
        assert!(run("v2", &[prev.clone()], None, Ok(None)).is_empty());
        assert!(run("v1", &[prev], Some(&db), Ok(None)).is_empty());
    }
}
