//! .github/app-check/kept-reviews.sh with a stand-in for `gh`: it may hand
//! back only a review that the New app check itself kept.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Artifact ids and run ids are the same number. `$STORE/<id>.zip` is an
/// artifact's content and `$STORE/<id>.run` its run.
const GH: &str = r#"#!/usr/bin/env bash
case "$2" in
  *"/artifacts?name=source-reviews-7&per_page=100") cat "$STORE/artifacts.json" ;;
  */zip) id=${2%/zip}; cat "$STORE/${id##*/}.zip" ;;
  */runs/*) cat "$STORE/${2##*/}.run" ;;
  *) echo "unexpected: $*" >&2; exit 9 ;;
esac
"#;

const TRUSTED: (&str, &str) = ("pull_request_target", ".github/workflows/review.yml");

struct Artifact {
    id: u32,
    day: u32,
    origin: (&'static str, &'static str),
    expired: bool,
}

fn artifact(id: u32, day: u32, origin: (&'static str, &'static str)) -> Artifact {
    Artifact {
        id,
        day,
        origin,
        expired: false,
    }
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rustyard-kept-reviews-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn store(dir: &Path, artifacts: &[Artifact]) {
    let listed: Vec<String> = artifacts
        .iter()
        .map(|a| {
            format!(
                r#"{{"id":{0},"expired":{1},"created_at":"2026-12-{2:02}T00:00:00Z","workflow_run":{{"id":{0}}}}}"#,
                a.id, a.expired, a.day
            )
        })
        .collect();
    std::fs::write(
        dir.join("artifacts.json"),
        format!(r#"{{"artifacts":[{}]}}"#, listed.join(",")),
    )
    .unwrap();
    for a in artifacts {
        let (event, path) = a.origin;
        std::fs::write(
            dir.join(format!("{}.run", a.id)),
            format!(r#"{{"event":"{event}","path":"{path}"}}"#),
        )
        .unwrap();
        std::fs::write(dir.join("review.json"), a.id.to_string()).unwrap();
        let zipped = Command::new("zip")
            .args(["-q", &format!("{}.zip", a.id), "review.json"])
            .current_dir(dir)
            .status()
            .unwrap();
        assert!(zipped.success());
    }
}

/// The id of the artifact the script fetched, if any.
fn fetched(dir: &Path) -> Option<String> {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("gh"), GH).unwrap();
    std::fs::set_permissions(bin.join("gh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = dir.join("out");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/app-check/kept-reviews.sh");
    let run = Command::new("bash")
        .arg(script)
        .arg("7")
        .arg(&out)
        .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()))
        .env("STORE", dir)
        .env("GITHUB_REPOSITORY", "owner/repo")
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert!(out.is_dir());
    let review = std::fs::read_to_string(out.join("review.json")).ok();
    std::fs::remove_dir_all(dir).ok();
    review
}

#[test]
fn the_newest_review_comes_back() {
    let dir = folder("newest");
    store(
        &dir,
        &[
            artifact(1, 3, TRUSTED),
            artifact(2, 5, TRUSTED),
            artifact(3, 4, TRUSTED),
        ],
    );
    assert_eq!(fetched(&dir).as_deref(), Some("2"));
}

#[test]
fn a_pull_requests_own_workflow_cannot_supply_a_review() {
    let dir = folder("forged");
    store(
        &dir,
        &[
            artifact(1, 1, TRUSTED),
            artifact(2, 2, ("pull_request", ".github/workflows/review.yml")),
            artifact(3, 3, ("pull_request_target", ".github/workflows/triage.yml")),
        ],
    );
    assert_eq!(fetched(&dir).as_deref(), Some("1"));
}

#[test]
fn an_expired_review_is_left_out() {
    let dir = folder("expired");
    let gone = Artifact {
        expired: true,
        ..artifact(1, 1, TRUSTED)
    };
    store(&dir, &[gone]);
    assert_eq!(fetched(&dir), None);
}

#[test]
fn no_answer_from_github_means_no_review() {
    assert_eq!(fetched(&folder("outage")), None);
}
