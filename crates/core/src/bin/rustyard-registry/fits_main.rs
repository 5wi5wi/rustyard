//! Whether a pull request that changes only files under `registry/` still
//! fits the current main, which other merges may have changed since its CI ran.

use super::validate::{partials, print_valid};
use rustyard_core::policy::{now_secs, rfc3339};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const REPO: &str = "rustyardorg/rustyard";

/// Run it in a clone of the repository whose `origin` is that repository.
pub(super) fn fits_main(pr: &str) -> Result<(), Vec<String>> {
    let work = Folder::new().map_err(|e| vec![e])?;
    let laid = lay_over_main(pr, &work.0).map_err(|e| vec![e])?;
    if !laid.problems.is_empty() {
        println!("{}", laid.problems.join("\n"));
        return Err(Vec::new());
    }
    let merged = work.0.join("merged/registry");
    print_valid(&merged)?;
    let ids: Vec<&str> = laid.ids.iter().map(String::as_str).collect();
    partials(&work.0.join("main/registry"), &merged, &ids, &rfc3339(now_secs())[..10])
}

#[derive(Default)]
struct Laid {
    ids: Vec<String>,
    problems: Vec<String>,
}

fn lay_over_main(pr: &str, work: &Path) -> Result<Laid, String> {
    let repo = std::env::var("GITHUB_REPOSITORY")
        .ok()
        .filter(|r| !r.is_empty())
        .unwrap_or_else(|| REPO.to_string());
    let shallow = line("git", &["rev-parse", "--is-shallow-repository"])? == "true";
    let head = line("gh", &["api", &format!("repos/{repo}/pulls/{pr}"), "--jq", ".head.sha"])?;
    fetch("main", shallow)?;
    let main = line("git", &["rev-parse", "FETCH_HEAD"])?;
    fetch(&head, shallow)?;
    let compare = format!("repos/{repo}/compare/{main}...{head}");
    let base = line("gh", &["api", &compare, "--jq", ".merge_base_commit.sha"])?;
    fetch(&base, shallow)?;

    let files = format!("repos/{repo}/pulls/{pr}/files");
    let files = output(
        "gh",
        &[
            "api",
            &files,
            "--paginate",
            "--jq",
            ".[] | [.status, .filename] | @json",
        ],
    )?;
    let files = files
        .split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .map(serde_json::from_slice)
        .collect::<Result<Vec<(String, String)>, _>>()
        .map_err(|e| format!("the pull request's files: {e}"))?;
    if files.is_empty() {
        return Err("Could not list the pull request's files.".into());
    }

    let registry = output("git", &["archive", &main, "registry"])?;
    let merged = work.join("merged");
    for dir in [&work.join("main"), &merged] {
        tar::Archive::new(registry.as_slice())
            .unpack(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }

    let mut laid = Laid::default();
    for (status, file) in &files {
        let target = merged.join(file);
        match status.as_str() {
            "added" if file.starts_with("registry/") => {
                if exists(&format!("{main}:{file}")) {
                    laid.problems.push(format!("{file} is already on main."));
                    continue;
                }
                write(&target, &output("git", &["show", &format!("{head}:{file}")])?)?;
                laid.ids.extend(app_id(file).map(str::to_string));
            }
            "modified" if file.starts_with("registry/") => {
                let before = work.join("base.toml");
                let theirs = work.join("theirs.toml");
                write(&before, &output("git", &["show", &format!("{base}:{file}")])?)?;
                write(&theirs, &output("git", &["show", &format!("{head}:{file}")])?)?;
                let clean = Command::new("git")
                    .args(["merge-file", "-q"])
                    .args([&target, &before, &theirs])
                    .status()
                    .is_ok_and(|s| s.success());
                if !clean {
                    laid.problems
                        .push(format!("{file} conflicts with main: merge main into the branch."));
                }
            }
            _ => laid
                .problems
                .push(format!("{file}: only changes under registry/ can be checked this way.")),
        }
    }
    Ok(laid)
}

fn app_id(file: &str) -> Option<&str> {
    let id = file.strip_prefix("registry/apps/")?.strip_suffix(".toml")?;
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    (!id.is_empty() && id.bytes().all(plain)).then_some(id)
}

/// `--depth` would turn a full local clone into a shallow one.
fn fetch(what: &str, shallow: bool) -> Result<(), String> {
    let mut args = vec!["fetch", "-q"];
    args.extend(shallow.then_some("--depth=1"));
    args.extend(["origin", what]);
    output("git", &args).map(drop)
}

fn exists(object: &str) -> bool {
    Command::new("git")
        .args(["cat-file", "-e", object])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    path.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(path, bytes))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn line(program: &str, args: &[&str]) -> Result<String, String> {
    let out = output(program, args)?;
    Ok(String::from_utf8_lossy(&out).trim().to_string())
}

fn output(program: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new(program)
        .args(args)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(format!("{program} {}: {}", args.join(" "), out.status))
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Result<Folder, String> {
        let dir = std::env::temp_dir().join(format!("rustyard-fits-main-{}", std::process::id()));
        std::fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(Folder(dir))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::app_id;

    #[test]
    fn only_a_manifest_names_an_app() {
        assert_eq!(app_id("registry/apps/ripgrep.toml"), Some("ripgrep"));
        for file in [
            "registry/apps/.toml",
            "registry/apps/a/b.toml",
            "registry/apps/A.toml",
            "registry/claims/a.toml",
        ] {
            assert_eq!(app_id(file), None, "{file}");
        }
    }
}
