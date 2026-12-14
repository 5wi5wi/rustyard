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
    pub alternatives: Vec<(&'a App, Relation, Option<&'a str>)>,
}

pub fn scan(index: &Index) -> Vec<Finding<'_>> {
    let os = crate::platform::Os::current();
    scan_with(index, which)
        .into_iter()
        .filter(|f| f.incumbent.os.is_empty() || os.is_some_and(|o| f.incumbent.os.contains(&o)))
        .collect()
}

/// `locate` maps a command name to where it is installed.
pub fn scan_with(index: &Index, locate: impl Fn(&str) -> Option<PathBuf>) -> Vec<Finding<'_>> {
    index
        .incumbents
        .iter()
        .filter_map(|inc| {
            let found_at = inc.commands.iter().find_map(|c| locate(c))?;
            let alternatives = index.alternatives_for(inc);
            (!alternatives.is_empty()).then_some(Finding {
                incumbent: inc,
                found_at,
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
