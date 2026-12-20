//! What Rustyard says about features, worded once so the command line, the
//! app, the website and the MCP servers say the same thing.

use crate::api::Coverage;
use crate::registry::Index;

/// "a", "a and b", "a, b and c".
pub fn and_list<'a>(items: impl IntoIterator<Item = &'a str>) -> String {
    joined(items, "and")
}

/// "a", "a or b", "a, b or c".
pub fn or_list<'a>(items: impl IntoIterator<Item = &'a str>) -> String {
    joined(items, "or")
}

fn joined<'a>(items: impl IntoIterator<Item = &'a str>, word: &str) -> String {
    let items: Vec<&str> = items.into_iter().collect();
    match items.as_slice() {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} {word} {last}", rest.join(", ")),
    }
}

fn names(index: &Index, ids: &[String]) -> Vec<String> {
    ids.iter().map(|id| index.feature_name(id).to_string()).collect()
}

fn feature_names(index: &Index, ids: &[String], join: fn(Vec<&str>) -> String) -> String {
    let names = names(index, ids);
    join(names.iter().map(String::as_str).collect())
}

/// How much of what was asked an app is known to have: "Split panes partly,
/// Tabs unknown". With `count`, it starts with "2 of 3 features" when the app
/// has any of them. Empty when the app fully has every feature asked and
/// `count` is false.
pub fn coverage_note(index: &Index, c: &Coverage, count: bool) -> String {
    let list = |ids: &[String]| feature_names(index, ids, |v| and_list(v));
    let asked = c.has.len() + c.partly.len() + c.lacks.len() + c.planned.len() + c.unknown.len();
    let has = c.has.len() + c.partly.len();
    let mut parts = Vec::new();
    if count && has > 0 {
        let plural = if asked == 1 { "" } else { "s" };
        parts.push(format!("{has} of {asked} feature{plural}"));
    }
    if !c.partly.is_empty() {
        parts.push(format!("{} partly", list(&c.partly)));
    }
    if !c.lacks.is_empty() {
        parts.push(format!("lacks {}", list(&c.lacks)));
    }
    if !c.planned.is_empty() {
        parts.push(format!("{} planned", list(&c.planned)));
    }
    if !c.unknown.is_empty() {
        parts.push(format!("{} unknown", list(&c.unknown)));
    }
    parts.join(", ")
}

/// The line about apps no claim speaks of for a needed feature.
///
/// `unknown` is how many such apps there are and `listed` how many apps the
/// search lists. When `shown` is false they were left out: "21 more apps have
/// no claim yet for Split panes: unknown, not missing." When `shown` is true
/// they are in the list: "21 of these apps have no claim yet for ...".
/// `None` when there are none.
pub fn unknown_line(index: &Index, need: &[String], unknown: usize, listed: usize, shown: bool) -> Option<String> {
    if unknown == 0 || need.is_empty() {
        return None;
    }
    let features = feature_names(index, need, |v| or_list(v));
    let apps = match (shown, unknown) {
        (true, 1) => "1 of these apps has".to_string(),
        (true, n) => format!("{n} of these apps have"),
        (false, n) => {
            let more = if listed == 0 { "" } else { " more" };
            match n {
                1 => format!("1{more} app has"),
                n => format!("{n}{more} apps have"),
            }
        }
    };
    Some(format!("{apps} no claim yet for {features}: unknown, not missing."))
}

/// The label of the button that lists the apps [`unknown_line`] counts.
pub fn show_unknown(unknown: usize) -> &'static str {
    if unknown == 1 { "Show it too" } else { "Show them too" }
}

/// The label of the button that takes those apps out of the list again.
pub fn hide_unknown(unknown: usize) -> &'static str {
    if unknown == 1 { "Hide it" } else { "Hide them" }
}

/// Why a feature cannot be pressed while [`MOST_FEATURES`](crate::search::MOST_FEATURES) are.
pub fn too_many_features() -> String {
    format!(
        "At most {} features at a time. Release one to pick this.",
        crate::search::MOST_FEATURES
    )
}

/// What to say when a search that needs features lists nothing. `narrowed`
/// is whether words or other filters narrowed it as well.
pub fn nothing_known(index: &Index, need: &[String], narrowed: bool) -> String {
    let needed = feature_names(index, need, |v| and_list(v));
    match narrowed {
        false => format!("No app is known to have {needed}."),
        true => format!("No app known to have {needed} matches this search."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::feature_tests;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn lists_read_like_sentences() {
        assert_eq!(and_list([]), "");
        assert_eq!(and_list(["a"]), "a");
        assert_eq!(and_list(["a", "b", "c"]), "a, b and c");
        assert_eq!(or_list(["a", "b"]), "a or b");
    }

    #[test]
    fn coverage_says_only_what_is_not_fully_known() {
        let index = feature_tests::index();
        let c = Coverage {
            has: ids(&["gpu-rendering"]),
            partly: ids(&["splits"]),
            unknown: ids(&["vim-keybindings"]),
            ..Coverage::default()
        };
        assert_eq!(
            coverage_note(&index, &c, true),
            "2 of 3 features, Split panes partly, Vim keybindings unknown"
        );
        assert_eq!(
            coverage_note(&index, &c, false),
            "Split panes partly, Vim keybindings unknown"
        );
        let full = Coverage {
            has: ids(&["splits"]),
            ..Coverage::default()
        };
        assert_eq!(coverage_note(&index, &full, false), "");
    }

    #[test]
    fn unknown_apps_are_never_called_missing() {
        let index = feature_tests::index();
        let need = ids(&["splits", "vim-keybindings"]);
        assert_eq!(
            unknown_line(&index, &need, 21, 2, false).unwrap(),
            "21 more apps have no claim yet for Split panes or Vim keybindings: unknown, not missing."
        );
        assert_eq!(
            unknown_line(&index, &need[..1], 1, 0, false).unwrap(),
            "1 app has no claim yet for Split panes: unknown, not missing."
        );
        assert_eq!(
            unknown_line(&index, &need[..1], 5, 7, true).unwrap(),
            "5 of these apps have no claim yet for Split panes: unknown, not missing."
        );
        assert_eq!(unknown_line(&index, &need, 0, 2, false), None);
        assert_eq!(show_unknown(1), "Show it too");
        assert_eq!(show_unknown(2), "Show them too");
        assert_eq!(hide_unknown(1), "Hide it");
        assert_eq!(
            nothing_known(&index, &need, true),
            "No app known to have Split panes and Vim keybindings matches this search."
        );
    }
}
