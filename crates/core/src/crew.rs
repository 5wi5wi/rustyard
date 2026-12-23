//! The people outside the team whose pull requests were merged: their level,
//! and what kind of work they did. Shared by the thank-you comment and the
//! contributors in the README.

use crate::credits::PEOPLE;

/// A contributor's level in the crew, from their merged pull requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    pub name: &'static str,
    /// Its badge is `https://rustyard.store/crew/<slug>.svg`. People copy that
    /// address into their profiles, so it never changes.
    pub slug: &'static str,
    /// Merged pull requests it takes.
    pub merged: usize,
}

/// Lowest first.
pub const LEVELS: [Level; 5] = [
    Level {
        name: "Deckhand",
        slug: "deckhand",
        merged: 1,
    },
    Level {
        name: "Rigger",
        slug: "rigger",
        merged: 3,
    },
    Level {
        name: "Crane operator",
        slug: "crane-operator",
        merged: 10,
    },
    Level {
        name: "Foreman",
        slug: "foreman",
        merged: 25,
    },
    Level {
        name: "Harbourmaster",
        slug: "harbourmaster",
        merged: 50,
    },
];

/// The level `merged` pull requests give, and the one after it.
pub fn level(merged: usize) -> (&'static Level, Option<&'static Level>) {
    let next = LEVELS.iter().position(|l| l.merged > merged);
    let reached = next.unwrap_or(LEVELS.len()).saturating_sub(1);
    (&LEVELS[reached], next.map(|i| &LEVELS[i]))
}

/// The team is credited on its own, and bots are not people to thank. `kind`
/// is GitHub's type for the account: `User` or `Bot`.
pub fn is_thanked(login: &str, kind: &str) -> bool {
    kind == "User"
        && !login.ends_with("[bot]")
        && !login.ends_with("-bot")
        && !PEOPLE.iter().any(|t| t.login.eq_ignore_ascii_case(login))
}

/// A jq filter that turns one of GitHub's pull requests into the line
/// [`Merged::parse`] reads, when it was merged into `main`.
pub const MERGED_JQ: &str = r#"select(.merged_at != null and .base.ref == "main" and .user != null) | [.number, .user.login, .user.type, .merged_at, ([.labels[].name] | join(",")), .title] | @tsv"#;

/// Triage sets this from a title's `feat`. With the scope `registry` the title
/// describes a listing, not a feature of Rustyard.
pub const FEATURE_LABEL: &str = "enhancement";

/// The same for a title's `fix`.
const BUG_LABEL: &str = "bug";

/// Labels of work on Rustyard itself.
const CODE_LABELS: [&str; 8] = [
    BUG_LABEL,
    FEATURE_LABEL,
    "website",
    "desktop app",
    "api & mcp",
    "packaging",
    "ci",
    "security",
];

/// A kind of work to collect, shown by the labels Triage sets.
#[derive(Debug, PartialEq, Eq)]
pub struct Stamp {
    pub icon: &'static str,
    pub name: &'static str,
    pub did: &'static str,
    pub labels: &'static [&'static str],
}

pub const STAMPS: [Stamp; 8] = [
    Stamp {
        icon: "📦",
        name: "Cargo",
        did: "added an app",
        labels: &["new app"],
    },
    Stamp {
        icon: "🐋",
        name: "Heavy lift",
        did: "added an app with 1,000 stars or more",
        labels: &["1k-10k stars", "10k+ stars"],
    },
    Stamp {
        icon: "📋",
        name: "Manifest",
        did: "improved a listed app",
        labels: &["registry"],
    },
    Stamp {
        icon: "🔧",
        name: "Wrench",
        did: "fixed a bug in Rustyard",
        labels: &[BUG_LABEL],
    },
    Stamp {
        icon: "⚙️",
        name: "Engine",
        did: "built a feature for Rustyard",
        labels: &[FEATURE_LABEL],
    },
    Stamp {
        icon: "🎨",
        name: "Paint",
        did: "worked on the website or the desktop app",
        labels: &["website", "desktop app"],
    },
    Stamp {
        icon: "🏗️",
        name: "Crane",
        did: "worked on packaging, CI, the API or MCP",
        labels: &["packaging", "ci", "api & mcp"],
    },
    Stamp {
        icon: "🧭",
        name: "Compass",
        did: "improved the documentation",
        labels: &["documentation"],
    },
];

impl Stamp {
    pub fn is_on(&self, pull: &Merged) -> bool {
        self.labels.iter().any(|l| pull.has_label(l))
    }
}

/// A pull request merged into `main`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    pub number: u64,
    pub login: String,
    /// GitHub's type for the author: `User` or `Bot`.
    pub kind: String,
    /// ISO 8601 in UTC, so it sorts as text.
    pub merged_at: String,
    pub labels: Vec<String>,
    pub title: String,
}

impl Merged {
    pub fn parse(line: &str) -> Option<Merged> {
        let mut parts = line.split('\t');
        let mut pull = Merged {
            number: parts.next()?.parse().ok()?,
            login: parts.next()?.to_string(),
            kind: parts.next()?.to_string(),
            merged_at: parts.next()?.to_string(),
            labels: parts
                .next()?
                .split(',')
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect(),
            title: parts.next()?.to_string(),
        };
        if pull.is_about_a_listing() {
            pull.labels.retain(|l| l != FEATURE_LABEL && l != BUG_LABEL);
        }
        Some(pull)
    }

    pub fn has_label(&self, label: &str) -> bool {
        self.labels.iter().any(|l| l == label)
    }

    fn is_about_a_listing(&self) -> bool {
        self.title
            .split_once(':')
            .is_some_and(|(kind, _)| kind.trim_end_matches('!').ends_with("(registry)"))
    }

    /// It fixed or improved Rustyard itself, not only what it lists.
    pub fn changes_rustyard(&self) -> bool {
        !self.has_label("new app") && !self.is_about_a_listing() && CODE_LABELS.iter().any(|l| self.has_label(l))
    }

    /// It corrected or added to what Rustyard says about an app it lists.
    pub fn updates_a_listing(&self) -> bool {
        !self.has_label("new app")
            && !self.changes_rustyard()
            && (self.is_about_a_listing() || self.has_label("registry"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pull(labels: &str, title: &str) -> Merged {
        Merged::parse(&format!("7\terkamyaman\tUser\t2026-12-20T00:00:07Z\t{labels}\t{title}")).unwrap()
    }

    #[test]
    fn levels_start_at_their_count_and_end_at_the_top() {
        let names = |n| {
            let (now, next) = level(n);
            (now.name, next.map(|l| l.name))
        };
        assert_eq!(names(1), ("Deckhand", Some("Rigger")));
        assert_eq!(names(2), ("Deckhand", Some("Rigger")));
        assert_eq!(names(24), ("Crane operator", Some("Foreman")));
        assert_eq!(names(25), ("Foreman", Some("Harbourmaster")));
        assert_eq!(names(50), ("Harbourmaster", None));
        assert_eq!(names(99), ("Harbourmaster", None));
        assert!(LEVELS.is_sorted_by(|a, b| a.merged < b.merged));
    }

    #[test]
    fn reads_what_gh_prints() {
        let p = pull("new app,0-100 stars", "Add x");
        assert_eq!((p.number, p.login.as_str(), p.kind.as_str()), (7, "erkamyaman", "User"));
        assert_eq!(p.labels, ["new app", "0-100 stars"]);
        assert!(pull("", "Add x").labels.is_empty());
        assert_eq!(Merged::parse("garbage"), None);
    }

    #[test]
    fn a_registry_title_is_no_feature_and_no_bug_in_rustyard() {
        let labels = |title| pull("registry,enhancement,bug", title).labels;
        assert_eq!(labels("fix(registry): correct a download"), ["registry"]);
        assert_eq!(labels("fix: read (registry): notes").len(), 3);
    }

    #[test]
    fn only_work_on_rustyard_itself_changes_rustyard() {
        assert!(pull("bug", "fix: compare versions").changes_rustyard());
        assert!(pull("bug,registry", "fix: read incumbents").changes_rustyard());
        assert!(pull("website", "feat(site): add a page").changes_rustyard());
        assert!(!pull("bug,registry", "fix(registry): use the icon").changes_rustyard());
        assert!(!pull("new app,enhancement", "feat: add x").changes_rustyard());
        assert!(!pull("registry", "Rename x").changes_rustyard());
        assert!(!pull("documentation", "docs: fix a typo").changes_rustyard());
    }

    #[test]
    fn a_change_to_a_listed_app_updates_a_listing() {
        assert!(pull("bug,registry", "fix(registry): use the icon").updates_a_listing());
        assert!(pull("registry", "Rename x").updates_a_listing());
        assert!(!pull("new app,registry", "feat(registry): add x").updates_a_listing());
        assert!(!pull("bug,registry", "fix: read incumbents").updates_a_listing());
        assert!(!pull("documentation", "docs: fix a typo").updates_a_listing());
    }
}
