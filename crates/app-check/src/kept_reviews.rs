//! Fetches the source reviews the newest earlier New app check of a pull
//! request kept, so that Claude is not paid to read the same release twice.
//! Without any, or when GitHub does not answer, the folder stays empty and
//! Claude reads again.

use crate::download::Folder;
use serde::Deserialize;
use std::path::Path;
use std::process::{Command, Stdio};

/// A pull request can change its own `pull_request` workflows and upload an
/// artifact with any name. A `pull_request_target` run always uses main's.
const TRUSTED: (&str, &str) = ("pull_request_target", ".github/workflows/review.yml");

#[derive(Deserialize)]
struct Artifacts {
    artifacts: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct Artifact {
    id: u64,
    expired: bool,
    created_at: String,
    workflow_run: RunId,
}

#[derive(Deserialize)]
struct RunId {
    id: u64,
}

#[derive(Deserialize)]
struct Run {
    event: String,
    path: String,
}

pub fn fetch(pr: &str, out: &Path) -> Result<(), String> {
    let repo = std::env::var("GITHUB_REPOSITORY").map_err(|_| "GITHUB_REPOSITORY is not set")?;
    let actions = format!("repos/{repo}/actions");
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let Some(listed) = api(&format!("{actions}/artifacts?name=source-reviews-{pr}&per_page=100")) else {
        println!("::warning::Could not list earlier source reviews.");
        return Ok(());
    };
    let work = Folder::new("kept-reviews")?;
    let zip = work.0.join("reviews.zip");
    for artifact in newest_first(&listed) {
        let run = artifact.workflow_run.id;
        if !trusted(&actions, run) {
            continue;
        }
        let Some(bytes) = api(&format!("{actions}/artifacts/{}/zip", artifact.id)) else {
            continue;
        };
        if std::fs::write(&zip, bytes).is_ok() && unzip(&zip, out) {
            println!("Reusing the source reviews of run {run}.");
            return Ok(());
        }
    }
    println!("No earlier source reviews.");
    Ok(())
}

fn newest_first(listed: &[u8]) -> Vec<Artifact> {
    let listed = serde_json::from_slice::<Artifacts>(listed).map_or_else(
        |e| {
            eprintln!("the list of source reviews: {e}");
            Vec::new()
        },
        |l| l.artifacts,
    );
    let mut artifacts: Vec<Artifact> = listed
        .into_iter()
        .filter_map(|a| serde_json::from_value(a).ok())
        .collect();
    artifacts.retain(|a| !a.expired);
    artifacts.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    artifacts.reverse();
    artifacts
}

fn trusted(actions: &str, run: u64) -> bool {
    api(&format!("{actions}/runs/{run}"))
        .and_then(|json| serde_json::from_slice::<Run>(&json).ok())
        .is_some_and(|r| (r.event.as_str(), r.path.as_str()) == TRUSTED)
}

fn unzip(zip: &Path, out: &Path) -> bool {
    Command::new("unzip")
        .arg("-qo")
        .arg(zip)
        .arg("-d")
        .arg(out)
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn api(path: &str) -> Option<Vec<u8>> {
    let out = Command::new("gh")
        .args(["api", path])
        .stderr(Stdio::inherit())
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

#[cfg(test)]
mod tests {
    use super::newest_first;

    #[test]
    fn an_artifact_without_a_run_hides_no_other() {
        let listed = br#"{"artifacts":[
            {"id":1,"expired":false,"created_at":"2026-12-02","workflow_run":null},
            {"id":2,"expired":false,"created_at":"2026-12-01","workflow_run":{"id":9}}]}"#;
        assert_eq!(newest_first(listed).iter().map(|a| a.id).collect::<Vec<_>>(), [2]);
    }
}
