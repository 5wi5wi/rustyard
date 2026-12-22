//! `registry/flagged.toml`: files VirusTotal flagged when an app was
//! submitted. The New app check compares later submissions with it, so a
//! flagged file or publisher is not forgotten when a new scan passes.
//! Only the registry's own checks read it; it is not in the index.

use super::audit::{Check, Outcome, plain};
use rustyard_core::features::is_day;
use rustyard_core::manifest::is_valid_id;
use rustyard_core::policy::is_sha256;
use rustyard_core::virustotal::report_url;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const FILE: &str = "flagged.toml";

/// What each engine that flags a file calls it, by engine.
pub type Detections = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flagged {
    pub app: String,
    pub repository: String,
    pub repo_id: u64,
    pub owner_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub file: String,
    pub sha256: String,
    /// `YYYY-MM-DD`.
    pub date: String,
    pub pull_request: u64,
    /// Why a maintainer no longer holds it against the app or its publisher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved: Option<String>,
    pub engines: Detections,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FlaggedFile {
    #[serde(default)]
    flagged: Vec<Flagged>,
}

/// The list in the registry at `dir`; empty when there is no file.
pub fn read(dir: &Path) -> Result<Vec<Flagged>, String> {
    match std::fs::read_to_string(dir.join(FILE)) {
        Ok(text) => parse(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

fn parse(text: &str) -> Result<Vec<Flagged>, String> {
    let file: FlaggedFile = toml::from_str(text).map_err(|e| e.to_string())?;
    Ok(file.flagged)
}

/// The entries as they are written in the file.
pub fn to_toml(entries: Vec<Flagged>) -> Result<String, String> {
    toml::to_string(&FlaggedFile { flagged: entries }).map_err(|e| e.to_string())
}

pub fn validate(entries: &[Flagged]) -> Vec<String> {
    let mut problems = Vec::new();
    for (i, f) in entries.iter().enumerate() {
        let mut problem = |what: String| problems.push(format!("`{}`: {what}", f.app));
        if !is_valid_id(&f.app) {
            problem("invalid app id".into());
        }
        if !is_sha256(&f.sha256) {
            problem(format!("`{}` is not a SHA-256", f.sha256));
        }
        if !is_day(&f.date) {
            problem(format!("`date` must be YYYY-MM-DD, not `{}`", f.date));
        }
        if f.engines.is_empty() {
            problem("`engines` is empty".into());
        }
        if f.resolved.as_ref().is_some_and(|r| r.trim().is_empty()) {
            problem("`resolved` is empty: say why".into());
        }
        if entries[..i].iter().any(|e| e.sha256.eq_ignore_ascii_case(&f.sha256)) {
            problem(format!("`{}` is listed twice", f.sha256));
        }
    }
    problems
}

/// What identifies a submitted app and the files it installs.
pub struct Submission {
    pub repo_id: Option<u64>,
    pub owner_id: Option<u64>,
    pub sha256: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Match {
    File,
    Repository,
    Owner,
}

impl Match {
    fn of(f: &Flagged, s: &Submission) -> Option<Match> {
        if s.sha256.iter().any(|h| h.eq_ignore_ascii_case(&f.sha256)) {
            Some(Match::File)
        } else if s.repo_id == Some(f.repo_id) {
            Some(Match::Repository)
        } else if s.owner_id == Some(f.owner_id) {
            Some(Match::Owner)
        } else {
            None
        }
    }

    fn describe(self) -> &'static str {
        match self {
            Match::File => "This exact file",
            Match::Repository => "An earlier file from this repository",
            Match::Owner => "Another app from this owner",
        }
    }
}

/// `check` with what the list says about the submission. An unresolved entry
/// needs a maintainer even when nothing is flagged now; a resolved one is
/// only mentioned.
pub fn compare(mut check: Check, list: &[Flagged], submission: &Submission, now: &Detections) -> Check {
    let mut found: Vec<(Match, &Flagged)> = list
        .iter()
        .filter_map(|f| Match::of(f, submission).map(|m| (m, f)))
        .collect();
    found.sort_by_key(|(m, f)| (f.resolved.is_some(), *m));
    for (m, f) in &found {
        check.detail.push(' ');
        check.detail.push_str(&history(*m, f, now));
    }
    let unresolved = found.iter().any(|(_, f)| f.resolved.is_none());
    if unresolved && check.outcome < Outcome::Wait {
        check.outcome = Outcome::Human;
        check.detail.push_str(&format!(
            " A maintainer decides, and adds `resolved` to the entry in `registry/{FILE}` once it is cleared."
        ));
    }
    check
}

fn history(m: Match, f: &Flagged, now: &Detections) -> String {
    let version = f
        .version
        .as_deref()
        .map(|v| format!(" {}", plain(v)))
        .unwrap_or_default();
    let mut text = format!(
        "{} was flagged before: `{}`{version} on {} by {} (#{}, [report]({})).",
        m.describe(),
        plain(&f.app),
        f.date,
        detections(f.engines.iter()),
        f.pull_request,
        report_url(&f.sha256),
    );
    if let Some(why) = &f.resolved {
        text.push_str(&format!(" Resolved: {}", plain(why)));
    } else if !now.is_empty() {
        let again: Vec<_> = now
            .iter()
            .filter(|(e, name)| f.engines.get(*e) == Some(*name))
            .collect();
        if again.is_empty() {
            text.push_str(" None of those detections came back.");
        } else {
            text.push_str(&format!(" The same detection came back from {}.", detections(again)));
        }
    }
    text
}

fn detections<'a>(found: impl IntoIterator<Item = (&'a String, &'a String)>) -> String {
    found
        .into_iter()
        .map(|(engine, name)| format!("{} (`{}`)", plain(engine), plain(name)))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTED: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn named(found: &[(&str, &str)]) -> Detections {
        found.iter().map(|(e, n)| (e.to_string(), n.to_string())).collect()
    }

    fn entry(resolved: Option<&str>) -> Flagged {
        Flagged {
            app: "tool".into(),
            repository: "https://github.com/a/tool".into(),
            repo_id: 1,
            owner_id: 2,
            version: Some("v1.0.0".into()),
            file: "tool-setup.exe".into(),
            sha256: LISTED.into(),
            date: "2026-12-22".into(),
            pull_request: 7,
            resolved: resolved.map(str::to_string),
            engines: named(&[
                ("APEX", "Malicious"),
                ("Microsoft Defender", "Trojan:Win32/Wacatac.C!ml"),
            ]),
        }
    }

    fn submission(repo_id: u64, owner_id: u64, sha256: &str) -> Submission {
        Submission {
            repo_id: Some(repo_id),
            owner_id: Some(owner_id),
            sha256: vec![sha256.into()],
        }
    }

    fn judged(outcome: Outcome, list: &[Flagged], s: &Submission, now: &Detections) -> Check {
        compare(Check::new("VirusTotal", outcome, "Scanned."), list, s, now)
    }

    #[test]
    fn an_unrelated_app_is_left_alone() {
        let c = judged(Outcome::Pass, &[entry(None)], &submission(8, 9, OTHER), &named(&[]));
        assert_eq!((c.outcome, c.detail.as_str()), (Outcome::Pass, "Scanned."));
    }

    #[test]
    fn a_listed_file_repository_or_owner_needs_a_maintainer_when_clean() {
        for (s, what) in [
            (submission(8, 9, &LISTED.to_uppercase()), "This exact file"),
            (submission(1, 9, OTHER), "An earlier file from this repository"),
            (submission(8, 2, OTHER), "Another app from this owner"),
        ] {
            let c = judged(Outcome::Pass, &[entry(None)], &s, &named(&[]));
            assert_eq!(c.outcome, Outcome::Human);
            assert!(
                c.detail.contains(&format!("{what} was flagged before: `tool` v1.0.0")),
                "{}",
                c.detail
            );
            assert!(
                c.detail.contains("Microsoft Defender (`Trojan:Win32/Wacatac.C!ml`)"),
                "{}",
                c.detail
            );
            assert!(!c.detail.contains("came back"), "{}", c.detail);
        }
    }

    #[test]
    fn a_failed_or_waiting_check_keeps_its_outcome() {
        for outcome in [Outcome::Wait, Outcome::Human, Outcome::Fail] {
            let c = judged(outcome, &[entry(None)], &submission(1, 2, OTHER), &named(&[]));
            assert_eq!(c.outcome, outcome);
            assert!(c.detail.contains("was flagged before"));
        }
    }

    #[test]
    fn says_whether_the_same_detections_came_back() {
        let s = submission(1, 2, OTHER);
        let same = named(&[("APEX", "Malicious"), ("Sophos", "Generic ML PUA")]);
        let c = judged(Outcome::Fail, &[entry(None)], &s, &same);
        assert!(
            c.detail
                .ends_with("The same detection came back from APEX (`Malicious`)."),
            "{}",
            c.detail
        );
        let renamed = named(&[("Microsoft Defender", "Trojan:Win32/Other")]);
        let c = judged(Outcome::Fail, &[entry(None)], &s, &renamed);
        assert!(
            c.detail.ends_with("None of those detections came back."),
            "{}",
            c.detail
        );
    }

    #[test]
    fn a_resolved_entry_is_only_mentioned() {
        let list = [entry(Some("Microsoft cleared it."))];
        let c = judged(Outcome::Pass, &list, &submission(1, 2, LISTED), &named(&[]));
        assert_eq!(c.outcome, Outcome::Pass);
        assert!(c.detail.ends_with("Resolved: Microsoft cleared it."), "{}", c.detail);
    }

    #[test]
    fn written_entries_read_back_the_same() {
        let mut odd = entry(None);
        odd.file = "a \"quoted\" name.exe".into();
        odd.version = None;
        let entries = vec![entry(Some("Cleared.")), odd];
        assert_eq!(parse(&to_toml(entries.clone()).unwrap()).unwrap(), entries);
    }

    #[test]
    fn finds_mistakes_in_the_list() {
        assert!(validate(&[entry(None)]).is_empty());
        let mut bad = entry(Some(" "));
        bad.date = "today".into();
        bad.engines.clear();
        assert_eq!(
            validate(&[entry(None), bad]),
            [
                "`tool`: `date` must be YYYY-MM-DD, not `today`".to_string(),
                "`tool`: `engines` is empty".into(),
                "`tool`: `resolved` is empty: say why".into(),
                format!("`tool`: `{LISTED}` is listed twice"),
            ]
        );
        assert!(parse("[[flagged]]\napp = \"tool\"\ntypo = 1\n").is_err());
    }
}
