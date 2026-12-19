//! Local, deterministic search over the registry index. Searching for an
//! incumbent ("vscode", "grep", "Elasticsearch") finds what replaces it;
//! searching for a name, category or keyword finds applications directly.

use crate::manifest::Relation;
use crate::platform::Os;
use crate::registry::{App, Index, normalize};
use frizbee::{Config, Matcher};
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
            (score > 0).then_some(Hit { app, score, replaces })
        })
        .collect();
    if hits.is_empty() {
        hits = misspelled(index, &q);
    }
    for hit in &mut hits {
        if os.is_some_and(|o| hit.app.supports(o)) {
            hit.score += 20;
        }
    }
    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then(a.app.partial_rust().cmp(&b.app.partial_rust()))
            .then(b.app.meta.stars.cmp(&a.app.meta.stars))
            .then(a.app.manifest.name.cmp(&b.app.manifest.name))
    });
    hits
}

/// Apps whose name, program or replaced software is close to `q`, for when
/// nothing matches it as typed: "zelij" finds zellij, "elastisearch" what
/// replaces Elasticsearch. Below 70% of what `q` scores against itself,
/// frizbee's matches on this registry were noise ("dicsord" finding vivid and
/// servo).
fn misspelled<'a>(index: &'a Index, q: &str) -> Vec<Hit<'a>> {
    let len = q.chars().count();
    if len < 4 {
        return Vec::new();
    }
    let typos = if len < 7 { 1 } else { 2 };
    let mut matcher = Matcher::new(q, &Config::default().max_typos(Some(typos)));
    let perfect = matcher.match_one(q, 0).map_or(0, |m| i64::from(m.score));
    index
        .apps
        .iter()
        .filter_map(|app| {
            let m = &app.manifest;
            let names = [m.name.as_str(), app.id()]
                .into_iter()
                .chain(m.binaries.iter().map(String::as_str));
            let own = closest(&mut matcher, perfect, names);
            let replaced = m
                .alternatives_to
                .iter()
                .map(|alt| {
                    let inc = index.incumbent(alt.name());
                    let names = std::iter::once(alt.name())
                        .chain(inc.map(|i| i.name.as_str()))
                        .chain(inc.into_iter().flat_map(|i| i.aliases.iter().map(String::as_str)));
                    (closest(&mut matcher, perfect, names), alt)
                })
                .max_by_key(|(score, alt)| (*score, alt.relation() == Relation::Direct))
                .filter(|(score, _)| *score > own);
            match replaced {
                Some((score, alt)) => Some(Hit {
                    app,
                    score,
                    replaces: Some((index.incumbent_name(alt.name()).to_string(), alt.relation())),
                }),
                None => (own > 0).then_some(Hit {
                    app,
                    score: own,
                    replaces: None,
                }),
            }
        })
        .collect()
}

/// The best score among `names`, or 0 when none comes within 70% of a
/// perfect match.
fn closest<'n>(matcher: &mut Matcher, perfect: i64, names: impl Iterator<Item = &'n str>) -> i64 {
    names
        .filter_map(|n| matcher.match_one(normalize(n), 0))
        .map(|m| i64::from(m.score))
        .filter(|&score| score * 10 >= perfect * 7)
        .max()
        .unwrap_or(0)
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
    fn misspelled_names_find_the_app() {
        assert_eq!(top("zelij"), "zellij");
        assert_eq!(top("ripgrp"), "ripgrep");
        assert_eq!(top("ripgerp"), "ripgrep");
        assert_eq!(top("helx"), "helix");
        let idx = index();
        assert!(search(&idx, "zelij", None)[0].replaces.is_none());
    }

    #[test]
    fn a_misspelled_incumbent_finds_what_replaces_it() {
        let idx = index();
        let hits = search(&idx, "elastisearch", None);
        let ids: Vec<&str> = hits.iter().take(2).map(|h| h.app.id()).collect();
        assert!(ids.contains(&"meilisearch") && ids.contains(&"quickwit"), "{ids:?}");
        assert_eq!(hits[0].replaces.as_ref().unwrap().0, "Elasticsearch");
    }

    #[test]
    fn misspellings_do_not_change_what_already_matches() {
        let idx = index();
        let names: Vec<&str> = search(&idx, "zed", None).iter().map(|h| h.app.id()).collect();
        assert!(!names.contains(&"zellij"), "{names:?}");
        assert!(search(&idx, "zj", None).is_empty());
        assert!(search(&idx, "qxqxqxqx", None).is_empty());
    }

    #[test]
    fn empty_query_lists_all() {
        assert_eq!(search(&index(), "", None).len(), index().apps.len());
    }
}
