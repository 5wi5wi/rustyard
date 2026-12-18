//! Local, deterministic search over the registry index. Searching for an
//! incumbent ("vscode", "grep", "Elasticsearch") finds what replaces it;
//! searching for a name, category or keyword finds applications directly.

use crate::manifest::Relation;
use crate::platform::Os;
use crate::registry::{App, Index, normalize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub struct Hit<'a> {
    pub app: &'a App,
    pub score: i64,
    /// Set when the hit is an alternative to what was searched for.
    pub replaces: Option<(String, Relation)>,
}

pub fn search<'a>(index: &'a Index, query: &str, os: Option<Os>) -> Vec<Hit<'a>> {
    let q = normalize(query);
    let words: Vec<String> = query
        .split_whitespace()
        .map(normalize)
        .filter(|w| w.len() >= 2)
        .collect();
    let mut hits: Vec<Hit> = index
        .apps
        .iter()
        .filter_map(|app| {
            let mut score: i64 = 0;
            let mut replaces = None;
            if q.is_empty() {
                score = 1;
            } else {
                for alt in &app.manifest.alternatives_to {
                    let inc = index.incumbent(alt.name());
                    let exact = inc.is_some_and(|i| i.matches_normalized(&q)) || normalize(alt.name()) == q;
                    let prefix = q.len() >= 3
                        && (normalize(alt.name()).starts_with(&q)
                            || inc.is_some_and(|i| normalize(&i.name).starts_with(&q)));
                    let maker = inc.and_then(|i| i.maker.as_deref()).map(normalize).unwrap_or_default();
                    let base = if exact {
                        1000
                    } else if !maker.is_empty() && maker == q {
                        750
                    } else if prefix {
                        600
                    } else if q.len() >= 3 && !maker.is_empty() && maker.starts_with(&q) {
                        550
                    } else {
                        0
                    };
                    if base > 0 {
                        let s = base + if alt.relation() == Relation::Direct { 50 } else { 0 };
                        if s > score {
                            score = s;
                            replaces = Some((index.incumbent_name(alt.name()).to_string(), alt.relation()));
                        }
                    }
                }
                let name = normalize(&app.manifest.name);
                let id = normalize(app.id());
                let is_binary = app.manifest.binaries.iter().any(|b| normalize(b) == q);
                let name_score = if name == q || id == q || is_binary {
                    900
                } else if name.starts_with(&q) || id.starts_with(&q) {
                    700
                } else if q.len() >= 3 && (name.contains(&q) || id.contains(&q)) {
                    500
                } else {
                    0
                };
                if name_score > score {
                    score = name_score;
                    replaces = None;
                }
                let keyword_score = app
                    .keywords()
                    .iter()
                    .map(|k| normalize(k))
                    .map(|k| {
                        if k == q {
                            650
                        } else if q.len() >= 3 && k.starts_with(&q) {
                            450
                        } else {
                            0
                        }
                    })
                    .max()
                    .unwrap_or(0);
                if keyword_score > score {
                    score = keyword_score;
                    replaces = None;
                }
                if score == 0 && words.len() > 1 {
                    // "replace grep", "alternative to vscode"
                    for alt in &app.manifest.alternatives_to {
                        let inc = index.incumbent(alt.name());
                        if words
                            .iter()
                            .any(|w| inc.is_some_and(|i| i.matches_normalized(w)) || normalize(alt.name()) == *w)
                        {
                            score = 800 + if alt.relation() == Relation::Direct { 50 } else { 0 };
                            replaces = Some((index.incumbent_name(alt.name()).to_string(), alt.relation()));
                        }
                    }
                }
                if score == 0 && !words.is_empty() {
                    // Each description word once per app, not once per query word.
                    let desc = app.description().to_lowercase();
                    let desc: HashSet<String> = desc.split(|c: char| !c.is_alphanumeric()).map(normalize).collect();
                    let cat = app.manifest.category.as_deref().map(normalize).unwrap_or_default();
                    let keywords: HashSet<String> = app.keywords().iter().map(|k| normalize(k)).collect();
                    for w in &words {
                        if keywords.contains(w) {
                            score += 100;
                        }
                        if &cat == w {
                            score += 150;
                        }
                        if w == "unofficial" && app.unofficial().is_some() {
                            score += 150;
                        }
                        if (w == "partial" || w == "partly") && app.partial_rust() {
                            score += 150;
                        }
                        if desc.contains(w) {
                            score += 100;
                        }
                    }
                }
            }
            if score == 0 {
                return None;
            }
            if os.is_some_and(|o| app.supports(o)) {
                score += 20;
            }
            Some(Hit { app, score, replaces })
        })
        .collect();
    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then(a.app.partial_rust().cmp(&b.app.partial_rust()))
            .then(b.app.meta.stars.cmp(&a.app.meta.stars))
            .then(a.app.manifest.name.cmp(&b.app.manifest.name))
    });
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{Index, bundled};

    fn index() -> Index {
        Index::parse(bundled().as_bytes()).unwrap()
    }

    fn top(q: &str) -> String {
        search(&index(), q, None)
            .first()
            .map(|h| h.app.id().to_string())
            .unwrap_or_default()
    }

    #[test]
    fn finds_alternatives_from_spec() {
        assert_eq!(top("VS Code"), "zed");
        assert_eq!(top("vscode"), "zed");
        assert_eq!(top("grep"), "ripgrep");
        assert_eq!(top("ls"), "eza");
        assert_eq!(top("cat"), "bat");
        assert_eq!(top("find"), "fd");
        assert_eq!(top("tmux"), "zellij");
        assert_eq!(top("bash"), "nushell");
        assert_eq!(top("git"), "jj");
        let es: Vec<String> = search(&index(), "Elasticsearch", None)
            .iter()
            .take(2)
            .map(|h| h.app.id().into())
            .collect();
        assert!(
            es.contains(&"meilisearch".to_string()) && es.contains(&"quickwit".to_string()),
            "{es:?}"
        );
    }

    #[test]
    fn finds_apps_by_keyword() {
        let mut index = index();
        assert!(search(&index, "teleprompter", None).is_empty());
        let id = index.apps[0].id().to_string();
        index.apps[0].meta.keywords = vec!["slides".into(), "teleprompter".into()];
        let top = |q: &str| search(&index, q, None).first().map(|h| h.app.id().to_string());
        assert_eq!(top("teleprompter").as_deref(), Some(id.as_str()));
        assert_eq!(top("telepr").as_deref(), Some(id.as_str()));
        let hits = search(&index, "teleprompter maker", None);
        assert!(hits.iter().any(|h| h.app.id() == id && h.replaces.is_none()));
    }

    #[test]
    fn finds_what_replaces_a_companys_software() {
        let mut index = index();
        assert!(search(&index, "jetbrains", None).is_empty());
        let intellij = index.incumbents.iter_mut().find(|i| i.id == "intellij-idea").unwrap();
        intellij.maker = Some("JetBrains".into());
        let hits = search(&index, "JetBrains", None);
        assert!(!hits.is_empty());
        for h in &hits {
            assert_eq!(
                h.replaces.as_ref().unwrap().0,
                "IntelliJ IDEA Ultimate",
                "{}",
                h.app.id()
            );
        }
        assert_eq!(search(&index, "jet", None)[0].app.id(), hits[0].app.id());
        assert!(search(&index, "je", None).iter().all(|h| h.replaces.is_none()));
    }

    #[test]
    fn finds_unofficial_clients() {
        let mut index = index();
        assert!(search(&index, "unofficial", None).is_empty());
        let id = index.apps[0].id().to_string();
        index.apps[0].meta.unofficial = Some("Instagram".into());
        let hits: Vec<&str> = search(&index, "unofficial", None).iter().map(|h| h.app.id()).collect();
        assert_eq!(hits, [id.as_str()]);
    }

    #[test]
    fn partial_rust_is_findable_and_ranks_after_the_rest() {
        let mut index = index();
        assert!(search(&index, "partly", None).is_empty());
        // The most starred app, which leads an equal-scored list.
        let first = search(&index, "", None)[0].app.id().to_string();
        index
            .apps
            .iter_mut()
            .find(|a| a.id() == first)
            .unwrap()
            .meta
            .partial_rust = true;
        let hits: Vec<&str> = search(&index, "partial", None).iter().map(|h| h.app.id()).collect();
        assert_eq!(hits, [first.as_str()]);
        assert_eq!(search(&index, "", None).last().unwrap().app.id(), first);
    }

    #[test]
    fn finds_by_name_and_reports_relation() {
        assert_eq!(top("ripgrep"), "ripgrep");
        assert_eq!(top("replace grep"), "ripgrep");
        assert_eq!(top("rg"), "ripgrep");
        let idx = index();
        let h = search(&idx, "grep", None);
        assert!(h[0].replaces.is_some());
    }

    #[test]
    fn empty_query_lists_all() {
        assert_eq!(search(&index(), "", None).len(), index().apps.len());
    }
}
