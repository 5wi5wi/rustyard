//! Fetches each submitted app's source at its release tag, for the jobs that
//! read it. No hook of the repository runs.

use crate::{App, read_json, valid_id};
use std::path::Path;
use std::process::Command;

pub fn clone_all(review: &str, root: &Path) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
    for app in read_json::<Vec<App>>(review)? {
        let Some(target) = &app.target else { continue };
        let Some(tag) = target.tag.as_deref().filter(|_| valid_id(&app.id)) else {
            continue;
        };
        let repo = format!("{}/{}", target.owner, target.repo);
        let fetched = Command::new("git")
            .args(["-c", "core.hooksPath=/dev/null", "-c", "advice.detachedHead=false"])
            .args([
                "clone",
                "-q",
                "--depth",
                "1",
                "--branch",
                tag,
                "--no-recurse-submodules",
            ])
            .arg(format!("https://github.com/{repo}"))
            .arg(root.join(&app.id))
            .status()
            .is_ok_and(|s| s.success());
        if !fetched {
            println!("{}: could not fetch {repo} at {tag}", app.id);
        }
    }
    Ok(())
}
