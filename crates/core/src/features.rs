//! What applications can do: a shared list of features
//! (`registry/features.toml`) and, per application, claims about which of
//! them it has (`registry/claims/<id>.toml`). Every claim links to where the
//! project says so. A feature with no claim is unknown, never "no".

use crate::manifest::{Manifest, hides_text, is_valid_id};
use crate::platform::Os;
use crate::registry::{App, Incumbent, normalize};
use crate::search::{FILLER, NEGATIONS, REPLACING, singular, words_of};
use frizbee::{Config, Matcher};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The categories a feature can be limited to.
pub const CATEGORIES: [&str; 8] = [
    "data",
    "development",
    "games",
    "productivity",
    "server",
    "social",
    "system",
    "terminal",
];

/// The longest quote or note a claim may carry.
pub const TEXT_MAX: usize = 240;

/// The longest evidence link a claim may carry.
pub const URL_MAX: usize = 300;

/// A feature applications can have, such as "GPU rendering".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feature {
    pub id: String,
    pub name: String,
    /// What the feature also goes by in a query: "gpu", "wgpu".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// The categories it is about. Empty means every category.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub applies_to: Vec<String>,
    /// One plain line on what having it means.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Ids it had before, so old claims point to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub renamed_from: Vec<String>,
}

impl Feature {
    pub fn applies_to_category(&self, category: Option<&str>) -> bool {
        self.applies_to.is_empty() || category.is_some_and(|c| self.applies_to.iter().any(|a| a == c))
    }
}

/// How far an application has a feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Yes,
    Partial,
    Plugin,
    Planned,
    No,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Yes => "Yes",
            State::Partial => "Partly",
            State::Plugin => "With a plugin",
            State::Planned => "Planned",
            State::No => "No",
        }
    }

    /// Has it now, at least in part.
    pub fn has(self) -> bool {
        matches!(self, State::Yes | State::Partial | State::Plugin)
    }
}

/// Who made a claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// A Rustyard maintainer.
    Maintainer,
    /// The application's own author.
    Author,
    /// Read from the project's own pages; the quote must be exact.
    Extracted,
    /// The project's own metadata, such as GitHub topics.
    Upstream,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Maintainer => "From Rustyard's maintainers",
            Source::Author => "From the app's author",
            Source::Extracted => "From the project's pages",
            Source::Upstream => "From the project's metadata",
        }
    }
}

/// That an application has, or does not have, one feature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub feature: String,
    pub state: State,
    pub source: Source,
    /// Where the project says so: an `https` page in its repository or on
    /// one of its own sites.
    pub evidence: String,
    /// The words on that page, exactly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    /// The day a person opened the evidence and agreed (`YYYY-MM-DD`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The systems it holds on, when not all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub os: Vec<Os>,
}

impl Claim {
    /// Where the claim comes from, for people: "From the project's pages,
    /// not checked" or "From Rustyard's maintainers, checked 2026-12-19".
    pub fn provenance(&self) -> String {
        match &self.checked {
            Some(day) => format!("{}, checked {day}", self.source.label()),
            None => format!("{}, not checked", self.source.label()),
        }
    }

    /// The systems the claim is limited to, for people: "macOS and Linux
    /// only". `None` when it holds on all of them.
    pub fn systems(&self) -> Option<String> {
        let mut os = self.os.clone();
        os.sort();
        os.dedup();
        match os.as_slice() {
            [] => None,
            all if all.len() == Os::ALL.len() => None,
            [one] => Some(format!("{} only", one.label())),
            [first @ .., last] => {
                let first: Vec<&str> = first.iter().map(|o| o.label()).collect();
                Some(format!("{} and {} only", first.join(", "), last.label()))
            }
        }
    }
}

impl Claim {
    /// Whether the claim speaks for `os`. With no system given, every claim
    /// does.
    pub fn holds_on(&self, os: Option<Os>) -> bool {
        os.is_none_or(|os| self.os.is_empty() || self.os.contains(&os))
    }
}

impl Feature {
    /// Its id, name and aliases: every way a query can name it.
    pub fn terms(&self) -> impl Iterator<Item = &str> {
        [self.id.as_str(), self.name.as_str()]
            .into_iter()
            .chain(self.aliases.iter().map(String::as_str))
    }
}

/// What an app's claim says about a feature on `os`. `None` when nobody
/// knows: no claim, or one for other systems only.
pub fn state_of(app: &App, feature: &str, os: Option<Os>) -> Option<State> {
    app.meta
        .features
        .iter()
        .find(|c| c.feature == feature && c.holds_on(os))
        .map(|c| c.state)
}

/// Features by every way a query can name them, so that "terminal with gpu
/// rendering and vi mode" reads as two features and the word "terminal".
/// Words are compared as search compares them: lowercase letters and digits,
/// a plural like its singular.
pub struct Vocabulary<'i> {
    by_key: HashMap<String, &'i Feature>,
    longest: usize,
    /// Every term normalized but whole, to find the closest to a typo.
    terms: Vec<(String, &'i Feature)>,
}

/// A feature read from a query, with the words that named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named<'i> {
    pub feature: &'i Feature,
    pub words: String,
}

impl<'i> Vocabulary<'i> {
    pub fn new(features: &'i [Feature]) -> Self {
        let mut by_key = HashMap::new();
        let mut longest = 1;
        let mut terms = Vec::new();
        for f in features {
            for term in f.terms() {
                let words: Vec<String> = words_of(term).collect();
                if words.is_empty() {
                    continue;
                }
                longest = longest.max(words.len());
                by_key.entry(key(&words)).or_insert(f);
                terms.push((words.concat(), f));
            }
        }
        Vocabulary { by_key, longest, terms }
    }

    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }

    /// The feature a whole text names by its id, name or an alias.
    pub fn get(&self, text: &str) -> Option<&'i Feature> {
        let words: Vec<String> = words_of(text).collect();
        if words.is_empty() || words.len() > self.longest {
            return None;
        }
        self.by_key.get(&key(&words)).copied()
    }

    /// The feature the longest run of words from `at` names, and how many
    /// words that run takes.
    pub fn at(&self, words: &[String], at: usize) -> Option<(&'i Feature, usize)> {
        let most = self.longest.min(words.len().saturating_sub(at));
        (1..=most)
            .rev()
            .find_map(|n| self.by_key.get(&key(&words[at..at + n])).map(|f| (*f, n)))
    }

    /// Up to `n` features whose id, name or alias is closest to `text`, for
    /// telling someone what they may have meant.
    pub fn closest(&self, text: &str, n: usize) -> Vec<&'i Feature> {
        let q = normalize(text);
        if q.is_empty() {
            return Vec::new();
        }
        let mut matcher = Matcher::new(&q, &Config::default().max_typos(Some(2)));
        let mut scored: Vec<(u16, &Feature)> = Vec::new();
        for (term, f) in &self.terms {
            let Some(m) = matcher.match_one(term.as_str(), 0) else {
                continue;
            };
            match scored.iter_mut().find(|(_, g)| g.id == f.id) {
                Some(best) => best.0 = best.0.max(m.score),
                None => scored.push((m.score, f)),
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
        scored.into_iter().take(n).map(|(_, f)| f).collect()
    }
}

/// How a run of words is looked up: joined, and in singular, so "split
/// panes" and "split pane" are one key.
fn key(words: &[String]) -> String {
    singular(&words.concat()).into_owned()
}

/// Reads a list from the index, leaving out entries this version does not
/// understand, so a registry can add a state, a source or a field without
/// older clients refusing the whole index.
pub(crate) fn lenient<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let values = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(values
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

const FEATURE_FIELDS: [&str; 6] = ["id", "name", "aliases", "applies_to", "description", "renamed_from"];

/// Code hosts that serve every project: a claims file cannot name them as
/// its own site. Its repository on GitHub needs no `sites` entry.
const SHARED_HOSTS: [&str; 8] = [
    "github.com",
    "raw.githubusercontent.com",
    "gist.github.com",
    "gist.githubusercontent.com",
    "objects.githubusercontent.com",
    "gitlab.com",
    "codeberg.org",
    "bitbucket.org",
];

/// `registry/features.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FeaturesFile {
    feature: Vec<toml::Table>,
}

/// `registry/claims/<id>.toml`.
#[derive(Debug, Deserialize)]
struct ClaimsFile {
    /// Sites of the project's own besides its repository, such as
    /// `https://wezterm.org/`, that evidence may link to.
    #[serde(default)]
    sites: Vec<String>,
    #[serde(flatten)]
    claims: BTreeMap<String, ClaimEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClaimEntry {
    state: State,
    source: Source,
    evidence: String,
    #[serde(default)]
    quote: Option<String>,
    #[serde(default)]
    checked: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    os: Vec<Os>,
}

/// Parses and checks `registry/features.toml`. Aliases may not be the name
/// of a program apps replace, so "vim" stays the editor, not a feature.
pub fn parse_features(text: &str, incumbents: &[Incumbent]) -> Result<Vec<Feature>, Vec<String>> {
    let tables: FeaturesFile = toml::from_str(text).map_err(|e| vec![e.to_string()])?;
    let mut errors = Vec::new();
    let mut features = Vec::new();
    for table in tables.feature {
        let id = table.get("id").and_then(|v| v.as_str()).unwrap_or("?").to_string();
        for key in table.keys().filter(|k| !FEATURE_FIELDS.contains(&k.as_str())) {
            errors.push(format!("`{id}`: unknown field `{key}`"));
        }
        match Feature::deserialize(toml::Value::Table(table)) {
            Ok(f) => features.push(f),
            Err(e) => errors.push(format!("`{id}`: {e}")),
        }
    }
    let mut ids = BTreeSet::new();
    let mut names: BTreeMap<String, &str> = BTreeMap::new();
    let programs: BTreeMap<String, &str> = incumbents
        .iter()
        .flat_map(|i| {
            [&i.id, &i.name]
                .into_iter()
                .chain(&i.aliases)
                .chain(&i.maker)
                .map(move |n| (normalize(n), i.id.as_str()))
        })
        .filter(|(n, _)| !n.is_empty())
        .collect();
    for f in &features {
        if !is_valid_id(&f.id) {
            errors.push(format!("invalid id `{}`", f.id));
        }
        if !ids.insert(f.id.as_str()) {
            errors.push(format!("duplicate id `{}`", f.id));
        }
        if f.name.trim().is_empty() {
            errors.push(format!("`{}` has no name", f.id));
        }
        for term in std::iter::once(&f.name).chain(&f.aliases) {
            if !is_plain(term, 64) {
                errors.push(format!(
                    "`{}`: `{term}` must be plain text of at most 64 characters",
                    f.id
                ));
            }
        }
        if let Some(d) = &f.description
            && !is_plain(d, TEXT_MAX)
        {
            errors.push(format!(
                "`{}`: the description must be one plain line of at most {TEXT_MAX} characters",
                f.id
            ));
        }
        for c in &f.applies_to {
            if !CATEGORIES.contains(&c.as_str()) {
                errors.push(format!(
                    "`{}`: unknown category `{c}` (one of {})",
                    f.id,
                    CATEGORIES.join(", ")
                ));
            }
        }
        let mut own = BTreeSet::new();
        for term in f.terms() {
            let n = normalize(term);
            if n.is_empty() {
                errors.push(format!("`{}`: empty alias", f.id));
                continue;
            }
            let k = key(&words_of(term).collect::<Vec<_>>());
            if !own.insert(k.clone()) {
                continue;
            }
            if let Some(program) = programs.get(&n) {
                errors.push(format!(
                    "`{}`: `{term}` is also the program `{program}` in incumbents.toml",
                    f.id
                ));
            }
            if words_of(term).any(|w| REPLACING.contains(&w.as_str())) {
                errors.push(format!(
                    "`{}`: `{term}` says to replace a program, which search reads as naming one",
                    f.id
                ));
            }
            if NEGATIONS.contains(&n.as_str()) || FILLER.contains(&n.as_str()) {
                errors.push(format!(
                    "`{}`: `{term}` is a word search skips; give a longer alias",
                    f.id
                ));
            }
            if let Some(other) = names.insert(k, &f.id) {
                errors.push(format!("`{term}` means both `{other}` and `{}`", f.id));
            }
        }
    }
    for f in &features {
        for old in &f.renamed_from {
            if ids.contains(old.as_str()) {
                errors.push(format!("`{}` was renamed from `{old}`, which is still an id", f.id));
            }
        }
    }
    if errors.is_empty() { Ok(features) } else { Err(errors) }
}

/// Parses and checks one application's claims, in the order of `features`.
pub fn parse_claims(text: &str, app: &Manifest, features: &[Feature]) -> Result<Vec<Claim>, Vec<String>> {
    let file: ClaimsFile = toml::from_str(text).map_err(|e| vec![e.to_string()])?;
    let mut errors = Vec::new();
    let mut sites = Vec::new();
    for s in &file.sites {
        match site_root(s) {
            Some(root) => sites.push(root),
            None => errors.push(format!(
                "`sites`: `{s}` must be the project's own site, as https://host with no path"
            )),
        }
    }
    let mut claims = Vec::new();
    for (key, entry) in file.claims {
        let Some(feature) = features.iter().find(|f| f.id == key) else {
            match features.iter().find(|f| f.renamed_from.contains(&key)) {
                Some(f) => errors.push(format!("`{key}` is now `{}`", f.id)),
                None => errors.push(format!("`{key}` is not in features.toml")),
            }
            continue;
        };
        if !feature.applies_to_category(app.category.as_deref()) {
            errors.push(format!(
                "`{key}` is only for {}, and `{}` is in {}",
                feature.applies_to.join(", "),
                app.id,
                app.category.as_deref().unwrap_or("no category")
            ));
        }
        let at = |problem: String| format!("`{key}`: {problem}");
        if entry.evidence.len() > URL_MAX {
            errors.push(at(format!("`evidence` is longer than {URL_MAX} characters")));
        } else if !evidence_allowed(&entry.evidence, app, &sites) {
            errors.push(at(format!(
                "`evidence` must be an https page in {} or on a site in `sites`",
                app.repository
            )));
        }
        match &entry.quote {
            Some(q) if !is_plain(q, TEXT_MAX) || q.trim().is_empty() => errors.push(at(format!(
                "`quote` must be one plain line of at most {TEXT_MAX} characters"
            ))),
            None if entry.state == State::No => {
                errors.push(at("a `no` needs a `quote` where the project says so".into()))
            }
            None if entry.source != Source::Maintainer => {
                errors.push(at("needs a `quote` from the evidence, word for word".into()))
            }
            _ => {}
        }
        if let Some(n) = &entry.note
            && !is_plain(n, TEXT_MAX)
        {
            errors.push(at(format!(
                "`note` must be one plain line of at most {TEXT_MAX} characters"
            )));
        }
        if let Some(day) = &entry.checked
            && !is_day(day)
        {
            errors.push(at(format!("`checked` must be a date like 2026-12-19, not `{day}`")));
        }
        claims.push(Claim {
            feature: key,
            state: entry.state,
            source: entry.source,
            evidence: entry.evidence,
            quote: entry.quote,
            checked: entry.checked,
            note: entry.note,
            os: entry.os,
        });
    }
    claims.sort_by_key(|c| features.iter().position(|f| f.id == c.feature));
    if errors.is_empty() { Ok(claims) } else { Err(errors) }
}

/// One line of at most `max` characters, with nothing that hides text.
pub fn is_plain(text: &str, max: usize) -> bool {
    text.chars().count() <= max && !text.chars().any(|c| c.is_control() || hides_text(c))
}

/// A real day, `YYYY-MM-DD`, from the year 2000 on.
pub fn is_day(day: &str) -> bool {
    let b = day.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    if !b
        .iter()
        .enumerate()
        .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return false;
    }
    let (Ok(year), Ok(month), Ok(d)) = (
        day[..4].parse::<u32>(),
        day[5..7].parse::<u32>(),
        day[8..].parse::<u32>(),
    ) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    year >= 2000 && (1..=days).contains(&d)
}

/// `https://host/` for a site given as `https://host` or `https://host/`.
fn site_root(site: &str) -> Option<String> {
    let host = site.strip_prefix("https://")?.trim_end_matches('/');
    let shared = SHARED_HOSTS.contains(&host) || host == "github.io" || host.ends_with(".githubusercontent.com");
    (is_host(host) && !shared).then(|| format!("https://{host}/"))
}

fn is_host(host: &str) -> bool {
    !host.is_empty()
        && host.contains('.')
        && host
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
}

/// In the application's GitHub repository, or on one of its own sites.
fn evidence_allowed(url: &str, app: &Manifest, sites: &[String]) -> bool {
    if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || hides_text(c))
    {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if !is_host(host) || !plain_path(&rest[host.len()..]) {
        return false;
    }
    if let Some((owner, repo)) = app.github() {
        let path = rest[host.len()..].to_ascii_lowercase();
        let repo_path = format!("/{}/{}/", owner.to_ascii_lowercase(), repo.to_ascii_lowercase());
        let in_repo = |h: &str| host == h && (path.starts_with(&repo_path) || path == repo_path.trim_end_matches('/'));
        if in_repo("github.com") || in_repo("raw.githubusercontent.com") {
            return true;
        }
    }
    sites.iter().any(|s| url.starts_with(s.as_str()))
}

/// No step that a browser would resolve to somewhere else: `.` or `..`
/// segments, also percent-encoded, or encoded and back slashes.
fn plain_path(path: &str) -> bool {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let lower = path.to_ascii_lowercase();
    if path.contains('\\') || lower.contains("%2f") || lower.contains("%5c") {
        return false;
    }
    !lower
        .split('/')
        .map(|segment| segment.replace("%2e", "."))
        .any(|segment| segment == "." || segment == "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn incumbents() -> Vec<Incumbent> {
        vec![Incumbent {
            id: "vim".into(),
            name: "Vim".into(),
            maker: None,
            aliases: vec!["neovim".into()],
            commands: Vec::new(),
            apps: Vec::new(),
            os: Vec::new(),
        }]
    }

    const FEATURES: &str = r#"
[[feature]]
id = "gpu-rendering"
name = "GPU rendering"
aliases = ["gpu", "hardware accelerated"]
applies_to = ["terminal"]

[[feature]]
id = "vim-keybindings"
name = "Vim keybindings"
aliases = ["vim mode", "vi mode"]

[[feature]]
id = "splits"
name = "Splits"
renamed_from = ["panes"]
"#;

    fn app() -> Manifest {
        Manifest::parse(
            r#"name = "WezTerm"
repository = "https://github.com/wezterm/wezterm"
category = "terminal""#,
            "wezterm",
        )
        .unwrap()
    }

    #[test]
    fn the_feature_list_parses() {
        let f = parse_features(FEATURES, &incumbents()).unwrap();
        assert_eq!(f.len(), 3);
        assert!(f[0].applies_to_category(Some("terminal")));
        assert!(!f[0].applies_to_category(Some("development")));
        assert!(f[1].applies_to_category(None));
    }

    #[test]
    fn an_alias_may_not_be_a_program_or_another_feature() {
        let bad = FEATURES.replace(r#"["vim mode", "vi mode"]"#, r#"["vim", "gpu"]"#);
        let errors = parse_features(&bad, &incumbents()).unwrap_err();
        assert!(errors.iter().any(|e| e.contains("program `vim`")), "{errors:?}");
        assert!(errors.iter().any(|e| e.contains("`gpu` means both")), "{errors:?}");
    }

    #[test]
    fn unknown_categories_and_bad_ids_fail() {
        let bad = FEATURES.replace(r#"applies_to = ["terminal"]"#, r#"applies_to = ["games2"]"#);
        assert!(parse_features(&bad, &incumbents()).unwrap_err()[0].contains("unknown category"));
        let bad = FEATURES.replace(r#"id = "splits""#, r#"id = "Splits!""#);
        assert!(parse_features(&bad, &incumbents()).is_err());
    }

    #[test]
    fn claims_parse_in_feature_order() {
        let features = parse_features(FEATURES, &incumbents()).unwrap();
        let claims = parse_claims(
            r#"sites = ["https://wezterm.org"]

[splits]
state = "yes"
source = "maintainer"
evidence = "https://wezterm.org/multiplexing.html"
checked = "2026-12-19"

[gpu-rendering]
state = "yes"
source = "extracted"
evidence = "https://github.com/wezterm/wezterm/blob/main/README.md"
quote = "A GPU-accelerated cross-platform terminal emulator"
os = ["linux"]
"#,
            &app(),
            &features,
        )
        .unwrap();
        assert_eq!(claims[0].feature, "gpu-rendering");
        assert_eq!(
            claims[1].provenance(),
            "From Rustyard's maintainers, checked 2026-12-19"
        );
        assert_eq!(claims[0].provenance(), "From the project's pages, not checked");
        assert_eq!(claims[0].systems().as_deref(), Some("Linux only"));
        assert_eq!(claims[1].systems(), None);
    }

    #[test]
    fn claims_need_evidence_from_the_project_and_a_quote() {
        let features = parse_features(FEATURES, &incumbents()).unwrap();
        let errors = |claims: &str| parse_claims(claims, &app(), &features).unwrap_err().join("\n");
        let claim = |evidence: &str, rest: &str| {
            format!("[splits]\nstate = \"yes\"\nsource = \"extracted\"\nevidence = \"{evidence}\"\n{rest}")
        };
        let quote = "quote = \"Splits\"";
        assert!(errors(&claim("https://example.com/wezterm", quote)).contains("`evidence`"));
        assert!(errors(&claim("http://github.com/wezterm/wezterm/", quote)).contains("`evidence`"));
        assert!(errors(&claim("https://github.com/wezterm/wezterm-evil/", quote)).contains("`evidence`"));
        assert!(errors(&claim("https://github.com/wezterm/wezterm/README.md", "")).contains("needs a `quote`"));
        assert!(errors(&claim("https://github.com/wezterm/wezterm", "quote = \"a\\nb\"")).contains("one plain line"));
        assert!(
            errors(&claim("https://github.com/wezterm/wezterm", "quote = \"x\u{202e}y\"")).contains("one plain line")
        );
        let no = "[splits]\nstate = \"no\"\nsource = \"maintainer\"\nevidence = \"https://github.com/wezterm/wezterm\"";
        assert!(errors(no).contains("a `no` needs a `quote`"));
    }

    #[test]
    fn claims_name_known_features_for_the_apps_category() {
        let features = parse_features(FEATURES, &incumbents()).unwrap();
        let claim = |key: &str| {
            format!(
                "[{key}]\nstate = \"yes\"\nsource = \"maintainer\"\nevidence = \"https://github.com/wezterm/wezterm\"\n"
            )
        };
        let editor = Manifest::parse(
            "name = \"Ed\"\nrepository = \"https://github.com/wezterm/wezterm\"\ncategory = \"development\"",
            "ed",
        )
        .unwrap();
        assert!(parse_claims(&claim("panes"), &app(), &features).unwrap_err()[0].contains("now `splits`"));
        assert!(parse_claims(&claim("telepathy"), &app(), &features).unwrap_err()[0].contains("not in features.toml"));
        assert!(
            parse_claims(&claim("gpu-rendering"), &editor, &features).unwrap_err()[0].contains("only for terminal")
        );
        assert!(parse_claims("[splits]\nstate = \"maybe\"", &app(), &features).is_err());
        assert!(parse_claims(&format!("{}flavour = 1", claim("splits")), &app(), &features).is_err());
        assert!(
            parse_claims(
                &format!("{}checked = \"19.12.2026\"", claim("splits")),
                &app(),
                &features
            )
            .unwrap_err()[0]
                .contains("`checked`")
        );
    }

    #[test]
    fn evidence_cannot_step_out_of_the_repository() {
        let features = parse_features(FEATURES, &incumbents()).unwrap();
        let claim = |evidence: &str| {
            format!(
                "[splits]\nstate = \"yes\"\nsource = \"extracted\"\nevidence = \"{evidence}\"\nquote = \"Splits\"\n"
            )
        };
        for evidence in [
            "https://github.com/wezterm/wezterm/../../evil/repo/blob/main/README.md",
            "https://github.com/wezterm/wezterm/%2e%2E/%2e%2e/evil/repo/blob/main/README.md",
            "https://raw.githubusercontent.com/wezterm/wezterm/../../evil/repo/main/README.md",
            "https://github.com/wezterm/wezterm/blob/main/.%2F..%2Fx",
            "https://github.com/wezterm/wezterm/blob/main/a\\..\\b",
            "https://github.com@evil.example/wezterm/wezterm/",
            "https://github.com:443/wezterm/wezterm/",
            "https://GitHub.com/wezterm/wezterm/",
        ] {
            assert!(parse_claims(&claim(evidence), &app(), &features).is_err(), "{evidence}");
        }
        for evidence in [
            "https://github.com/wezterm/wezterm",
            "https://github.com/WezTerm/WezTerm/blob/0f1e/README.md#tabs",
            "https://raw.githubusercontent.com/wezterm/wezterm/0f1e/docs/..config.md",
        ] {
            assert!(parse_claims(&claim(evidence), &app(), &features).is_ok(), "{evidence}");
        }
    }

    #[test]
    fn a_shared_code_host_is_not_a_projects_site() {
        let features = parse_features(FEATURES, &incumbents()).unwrap();
        for site in [
            "https://github.com",
            "https://raw.githubusercontent.com",
            "https://gitlab.com/",
            "https://github.io",
        ] {
            let text = format!(
                "sites = [\"{site}\"]\n[splits]\nstate = \"yes\"\nsource = \"extracted\"\nevidence = \"{site}/evil/repo/README.md\"\nquote = \"Splits\"\n"
            );
            assert!(parse_claims(&text, &app(), &features).is_err(), "{site}");
        }
    }

    #[test]
    fn an_alias_search_skips_or_reads_as_another_feature_fails() {
        let extra = "\n[[feature]]\nid = \"sync\"\nname = \"Sync\"\naliases = [\"no\"]\n";
        let err = parse_features(&format!("{FEATURES}{extra}"), &incumbents()).unwrap_err();
        assert!(err.iter().any(|e| e.contains("a word search skips")), "{err:?}");
        let extra = "\n[[feature]]\nid = \"split-view\"\nname = \"Split view\"\naliases = [\"split\"]\n";
        let err = parse_features(&format!("{FEATURES}{extra}"), &incumbents()).unwrap_err();
        assert!(
            err.iter().any(|e| e.contains("means both `splits` and `split-view`")),
            "{err:?}"
        );
    }

    #[test]
    fn days_must_exist() {
        assert!(is_day("2024-02-29"));
        assert!(!is_day("2026-02-29"));
        assert!(!is_day("2026-02-31"));
        assert!(!is_day("2026-04-31"));
        assert!(!is_day("0000-01-01"));
        assert!(!is_day("2026-13-01"));
        assert!(!is_day("2026-1-01"));
    }

    #[test]
    fn names_and_aliases_are_plain_text() {
        let bad = FEATURES.replace(r#"name = "Splits""#, "name = \"Splits\\u202Eevil\"");
        assert!(parse_features(&bad, &incumbents()).unwrap_err()[0].contains("plain text"));
        let bad = FEATURES.replace(r#"name = "Splits""#, "name = \"Splits\"\nicon = \"x\"");
        assert!(parse_features(&bad, &incumbents()).unwrap_err()[0].contains("unknown field `icon`"));
    }

    #[test]
    fn an_index_with_claims_this_version_does_not_know_still_loads() {
        let mut json: serde_json::Value = serde_json::from_str(&crate::registry::bundled()).unwrap();
        json["features"] = serde_json::json!([
            {"id": "splits", "name": "Splits"},
            {"id": "tabs", "name": "Tabs", "icon": "new field"}
        ]);
        json["apps"][0]["meta"]["features"] = serde_json::json!([
            {"feature": "splits", "state": "yes", "source": "maintainer", "evidence": "https://example.org/"},
            {"feature": "tabs", "state": "someday", "source": "maintainer", "evidence": "https://example.org/"},
            {"feature": "tabs", "state": "yes", "source": "community", "evidence": "https://example.org/"}
        ]);
        let index = crate::registry::Index::parse(json.to_string().as_bytes()).unwrap();
        assert_eq!(index.features.len(), 2);
        assert_eq!(index.apps[0].meta.features.len(), 1);
        assert_eq!(index.apps[0].meta.features[0].feature, "splits");
    }

    #[test]
    fn sites_are_bare_https_hosts() {
        let features = parse_features(FEATURES, &incumbents()).unwrap();
        let errors = parse_claims(
            "sites = [\"http://wezterm.org\", \"https://wezterm.org/docs\"]",
            &app(),
            &features,
        )
        .unwrap_err();
        assert_eq!(errors.len(), 2, "{errors:?}");
    }
}
