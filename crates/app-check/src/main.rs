//! The New app check's look at a submitted app's source, at the release tag
//! Rustyard would install: cargo-deny checks its dependencies, and Claude
//! reads the code where harm usually hides. It never builds or runs the code.
//!
//! `rustyard-app-check source <review.json> <src-root> <crates-dir> <deny.toml> <out.json>`
//! reads the apps from the `review` job's `review.json`, finds each one's
//! clone in `<src-root>/<id>` and what `crates.sh` found in its programs in
//! `<crates-dir>/<id>`, and writes one part per app and check for the
//! `verdict` job. With `SOURCE_REVIEWS` set to a folder, it keeps each review
//! Claude finishes there and reuses it for the same release instead of
//! paying for it again.

mod build;
mod collect;
mod deny;
mod flags;
mod kept;
mod patches;
mod review;

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::ExitCode;

/// The fields of the `review` job's `AppReview` this needs.
#[derive(Deserialize)]
struct App {
    id: String,
    target: Option<Target>,
    #[serde(default)]
    checks: Vec<Prior>,
}

/// A check the `review` job already ran.
#[derive(Deserialize)]
struct Prior {
    outcome: String,
}

#[derive(Deserialize)]
struct Target {
    owner: String,
    repo: String,
    tag: Option<String>,
    #[serde(default)]
    files: Vec<serde_json::Value>,
}

/// The `verdict` job's `Part`.
#[derive(Serialize)]
struct Part {
    app: String,
    check: Check,
}

#[derive(Debug, Serialize)]
pub struct Check {
    name: &'static str,
    outcome: Outcome,
    detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Pass,
    /// Told to people who install the app, such as a crate with a known
    /// vulnerability. It does not stop the listing.
    Noted,
    /// Runs again with the check it waits for.
    Wait,
    Human,
    Fail,
}

pub const SOURCE: &str = "Source review";
pub const DEPENDENCIES: &str = "Dependencies";
pub const BUILD: &str = "Build match";
pub const FLAGS: &str = "Red flags";

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [cmd, review, root, crates, deny_toml, out] = args.as_slice() else {
        eprintln!("usage: rustyard-app-check source <review.json> <src-root> <crates-dir> <deny.toml> <out.json>");
        return ExitCode::from(2);
    };
    if cmd != "source" {
        eprintln!("unknown command: {cmd}");
        return ExitCode::from(2);
    }
    let paths = Paths {
        review: Path::new(review),
        root: Path::new(root),
        crates: Path::new(crates),
        deny_toml: Path::new(deny_toml),
        out: Path::new(out),
    };
    match run(&paths).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

struct Paths<'a> {
    review: &'a Path,
    root: &'a Path,
    crates: &'a Path,
    deny_toml: &'a Path,
    out: &'a Path,
}

async fn run(paths: &Paths<'_>) -> Result<(), String> {
    let Paths {
        review,
        root,
        crates,
        deny_toml,
        out,
    } = *paths;
    let text = std::fs::read_to_string(review).map_err(|e| format!("{}: {e}", review.display()))?;
    let apps: Vec<App> = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", review.display()))?;
    let client = std::env::var("ANTHROPIC_API_KEY")
        .is_ok_and(|k| !k.is_empty())
        .then(anthropic::Client::from_env)
        .and_then(Result::ok);
    let limit = std::env::var("CLAUDE_LIMIT").ok().filter(|l| !l.is_empty());
    let reviews = std::env::var_os("SOURCE_REVIEWS")
        .filter(|d| !d.is_empty())
        .map(std::path::PathBuf::from);
    let mut parts = Vec::new();
    for app in apps {
        let Some(target) = app.target else { continue };
        let src = root.join(&app.id);
        let checks = if !src.join(".git").exists() {
            let why = match target.tag {
                None => "No release tag to read the source at.",
                Some(_) => "The source at the release tag could not be fetched.",
            };
            vec![
                Check::new(DEPENDENCIES, Outcome::Human, why),
                Check::new(FLAGS, Outcome::Human, why),
                Check::new(BUILD, Outcome::Human, why),
                Check::new(SOURCE, Outcome::Human, why),
            ]
        } else {
            let patches = patches::check(&src).await;
            let mut checks = vec![deny::check(&src, deny_toml, &patches), flags::check(&src)];
            if !target.files.is_empty() {
                checks.push(build::check(&src, &crates.join(&app.id)));
            }
            let free_failed = checks.iter().any(|c| c.outcome == Outcome::Fail);
            let repo = format!("{}/{}", target.owner, target.repo);
            let release = reviews.as_deref().zip(kept::commit(&src));
            let earlier = release
                .as_ref()
                .and_then(|(dir, commit)| kept::read(dir, &repo, commit));
            let source = match (gate(&app.checks, free_failed, limit.as_deref(), earlier), &client) {
                (Some(held), _) => held,
                (None, Some(c)) => {
                    let check = review::review(c, &repo, &src, &patches).await;
                    if let Some((dir, commit)) = &release {
                        kept::write(dir, &repo, commit, &check);
                    }
                    check
                }
                (None, None) => Check::new(SOURCE, Outcome::Human, "Not reviewed: `ANTHROPIC_API_KEY` is not set."),
            };
            checks.push(source);
            checks
        };
        for check in checks {
            println!("{}: {}: {:?}: {}", app.id, check.name, check.outcome, check.detail);
            parts.push(Part {
                app: app.id.clone(),
                check,
            });
        }
    }
    let json = serde_json::to_string_pretty(&parts).map_err(|e| e.to_string())?;
    std::fs::write(out, json).map_err(|e| format!("{}: {e}", out.display()))
}

/// Why Claude does not review an app now, if it does not. Claude is paid
/// for, so it does not read an app that a check the `review` job ran or a
/// free check of its source (`free_failed`) already failed, and it reads only
/// within the workflow's limits (`limit`: why not). An `earlier` review of
/// the same release stands in for it, asked or not. A check that
/// needs a maintainer does not hold it back: the maintainer decides with the
/// review.
fn gate(prior: &[Prior], free_failed: bool, limit: Option<&str>, earlier: Option<Check>) -> Option<Check> {
    let any = |o: &str| prior.iter().any(|p| p.outcome == o);
    if any("fail") || free_failed {
        return Some(Check::new(SOURCE, Outcome::Human, "Not run: another check failed."));
    }
    if any("wait") {
        return Some(Check::new(SOURCE, Outcome::Wait, "Runs once the other checks pass."));
    }
    if earlier.is_some() {
        return earlier;
    }
    limit.map(|why| Check::new(SOURCE, Outcome::Human, format!("Not run: {}", plain(why))))
}

impl Check {
    pub fn new(name: &'static str, outcome: Outcome, detail: impl Into<String>) -> Check {
        Check {
            name,
            outcome,
            detail: detail.into(),
        }
    }
}

/// Text from the source or a tool, safe in a comment: no markup, links or
/// mentions of its own.
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '`' => out.push('\''),
            '|' => out.push('/'),
            '<' => out.push('‹'),
            '>' => out.push('›'),
            '[' => out.push('('),
            ']' => out.push(')'),
            '@' => out.push_str("@\u{2060}"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prior(outcomes: &[&str]) -> Vec<Prior> {
        outcomes.iter().map(|o| Prior { outcome: o.to_string() }).collect()
    }

    #[test]
    fn claude_reads_what_no_other_check_failed() {
        assert!(gate(&prior(&["pass", "pass"]), false, None, None).is_none());
        assert!(gate(&prior(&["pass", "human"]), false, None, None).is_none());
        assert_eq!(
            gate(&prior(&["pass", "wait"]), false, None, None).unwrap().outcome,
            Outcome::Wait
        );
        assert_eq!(
            gate(&prior(&["wait", "fail"]), false, None, None).unwrap().outcome,
            Outcome::Human
        );
        assert_eq!(
            gate(&prior(&["pass"]), true, None, None).unwrap().outcome,
            Outcome::Human
        );
    }

    #[test]
    fn the_workflow_limit_stops_a_review() {
        let held = gate(&prior(&["pass"]), false, Some("too many checks today."), None).unwrap();
        assert_eq!(
            (held.outcome, held.detail.as_str()),
            (Outcome::Human, "Not run: too many checks today.")
        );
    }

    #[test]
    fn an_earlier_review_of_the_release_stands_in_asked_or_not() {
        let earlier = || {
            Some(Check::new(
                SOURCE,
                Outcome::Pass,
                "From the last review of this release: clean.",
            ))
        };
        let kept = gate(&prior(&["pass"]), false, Some("paused."), earlier()).unwrap();
        assert_eq!(kept.outcome, Outcome::Pass);
        assert_eq!(
            gate(&prior(&["pass"]), false, None, earlier()).unwrap().outcome,
            Outcome::Pass
        );
        assert!(gate(&prior(&["pass"]), false, None, None).is_none());
        assert_eq!(
            gate(&prior(&["pass"]), true, Some("paused."), earlier())
                .unwrap()
                .outcome,
            Outcome::Human
        );
        assert_eq!(
            gate(&prior(&["wait"]), false, Some("paused."), earlier())
                .unwrap()
                .outcome,
            Outcome::Wait
        );
    }
}
