//! "Oxidize your stack": find well-known software on this machine and
//! suggest Rust alternatives. Detection only looks for executables on PATH;
//! nothing leaves the machine and nothing is ever uninstalled.

use crate::manifest::Relation;
use crate::pkgmgr::which;
use crate::registry::{App, Incumbent, Index};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Finding<'a> {
    pub incumbent: &'a Incumbent,
    pub found_at: PathBuf,
    /// The names it was found under, such as `pip` and `pip3`.
    pub commands: Vec<String>,
    pub alternatives: Vec<(&'a App, Relation, Option<&'a str>)>,
}

pub fn scan(index: &Index) -> Vec<Finding<'_>> {
    let os = crate::platform::Os::current();
    scan_with(index, |c| which(c).or_else(|| built_in(c)))
        .into_iter()
        .filter(|f| f.incumbent.os.is_empty() || os.is_some_and(|o| f.incumbent.os.contains(&o)))
        .collect()
}

/// Names PowerShell itself answers to, without a program on PATH.
fn built_in(command: &str) -> Option<PathBuf> {
    (cfg!(windows) && ["ls", "cat", "diff", "man"].contains(&command))
        .then(|| which("powershell"))
        .flatten()
}

/// `locate` maps a command name to where it is installed.
pub fn scan_with(index: &Index, locate: impl Fn(&str) -> Option<PathBuf>) -> Vec<Finding<'_>> {
    index
        .incumbents
        .iter()
        .filter_map(|inc| {
            let mut found_at = None;
            let mut commands = Vec::new();
            for c in &inc.commands {
                if let Some(p) = locate(c) {
                    found_at.get_or_insert(p);
                    commands.push(c.clone());
                }
            }
            let found_at = found_at?;
            let alternatives = index.alternatives_for(inc);
            (!alternatives.is_empty()).then_some(Finding {
                incumbent: inc,
                found_at,
                commands,
                alternatives,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::BUNDLED;

    #[test]
    fn detects_from_fake_path() {
        let index = Index::parse(BUNDLED.as_bytes()).unwrap();
        let found = scan_with(&index, |c| {
            (c == "grep" || c == "code").then(|| PathBuf::from(format!("/usr/bin/{c}")))
        });
        let ids: Vec<&str> = found.iter().map(|f| f.incumbent.id.as_str()).collect();
        assert!(ids.contains(&"grep") && ids.contains(&"vscode"), "{ids:?}");
        let grep = found.iter().find(|f| f.incumbent.id == "grep").unwrap();
        assert_eq!(grep.alternatives[0].0.id(), "ripgrep");
    }
}
