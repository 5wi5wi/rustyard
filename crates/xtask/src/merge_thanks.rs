use crate::release_thanks::{REPO, is_thanked};
use rustyard_core::credits::{LEVELS, Level};
use std::collections::BTreeMap;
use std::process::Command;

const SITE: &str = "https://rustyard.store";

/// A pull request merged into `main`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Merged {
    number: u64,
    login: String,
    /// GitHub's type for the author: `User` or `Bot`.
    kind: String,
    /// ISO 8601 in UTC, so it sorts as text.
    merged_at: String,
    labels: Vec<String>,
}

/// Triage sets this from a title's `feat`. With the scope `registry` the title
/// describes a listing, not a feature of Rustyard.
const FEATURE_LABEL: &str = "enhancement";

/// A kind of work to collect, shown by the labels Triage sets.
struct Stamp {
    icon: &'static str,
    name: &'static str,
    did: &'static str,
    labels: &'static [&'static str],
}

const STAMPS: [Stamp; 8] = [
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
        did: "fixed a bug",
        labels: &["bug"],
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

/// Print the comment that thanks the author of merged pull request `number`.
/// Prints nothing for the team, bots, and one not merged into `main`.
pub fn run(number: &str) -> Result<(), String> {
    let number: u64 = number.parse().map_err(|_| format!("not a number: {number}"))?;
    let repo = std::env::var("GITHUB_REPOSITORY").unwrap_or_else(|_| REPO.to_string());
    let fields = r#"select(.merged_at != null and .base.ref == "main" and .user != null) | [.number, .user.login, .user.type, .merged_at, ([.labels[].name] | join(",")), .title] | @tsv"#;
    let this = gh(&format!("repos/{repo}/pulls/{number}"), fields)?;
    let Some(this) = this.lines().find_map(parse_merged) else {
        return Ok(());
    };
    if !is_thanked(&this.login, &this.kind) {
        return Ok(());
    }
    let listed = gh(
        &format!("repos/{repo}/pulls?state=closed&base=main&per_page=100"),
        &format!(".[] | {fields}"),
    )?;
    let history = history(&this, listed.lines().filter_map(parse_merged));
    let added = gh(
        &format!("repos/{repo}/pulls/{number}/files?per_page=100"),
        r#".[] | select(.status == "added" and (.filename | startswith("registry/apps/"))) | [.filename, (.patch // "" | capture("(?m)^\\+repository\\s*=\\s*\"https://github\\.com/(?<owner>[^/\"]+)/") | .owner)] | @tsv"#,
    )?;
    let added: Vec<(&str, &str)> = added.lines().filter_map(parse_added).collect();
    let orgs = if added.is_empty() {
        String::new()
    } else {
        gh(&format!("users/{}/orgs?per_page=100", this.login), ".[].login").unwrap_or_default()
    };
    let own = own_apps(&added, &this.login, &orgs);
    print!("{}", comment(&repo, &history, &this, &own));
    Ok(())
}

fn gh(path: &str, jq: &str) -> Result<String, String> {
    let out = Command::new("gh")
        .args(["api", "--paginate", path, "--jq", jq])
        .output()
        .map_err(|e| format!("gh api: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "gh api {path}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn parse_merged(line: &str) -> Option<Merged> {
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
    };
    if is_registry_title(parts.next()?) {
        pull.labels.retain(|l| l != FEATURE_LABEL);
    }
    Some(pull)
}

fn is_registry_title(title: &str) -> bool {
    title
        .split_once(':')
        .is_some_and(|(kind, _)| kind.trim_end_matches('!').ends_with("(registry)"))
}

/// An added app's id and the owner of its repository.
fn parse_added(line: &str) -> Option<(&str, &str)> {
    let (file, owner) = line.split_once('\t')?;
    let id = file.strip_prefix("registry/apps/")?.strip_suffix(".toml")?;
    id.chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        .then_some((id, owner))
}

/// The added apps whose repository belongs to `login` or to an organisation
/// they are a public member of.
fn own_apps<'a>(added: &[(&'a str, &str)], login: &str, orgs: &str) -> Vec<&'a str> {
    added
        .iter()
        .filter(|(_, owner)| {
            std::iter::once(login)
                .chain(orgs.lines())
                .any(|l| l.eq_ignore_ascii_case(owner))
        })
        .map(|(id, _)| *id)
        .collect()
}

/// The pull requests of people to thank up to and including `this`, oldest
/// first. GitHub's list can lag behind a merge, so `this` is added to it.
fn history(this: &Merged, listed: impl Iterator<Item = Merged>) -> Vec<Merged> {
    let mut by_number: BTreeMap<u64, Merged> = listed.map(|p| (p.number, p)).collect();
    by_number.insert(this.number, this.clone());
    let order = |p: &Merged| (p.merged_at.clone(), p.number);
    let mut pulls: Vec<Merged> = by_number
        .into_values()
        .filter(|p| is_thanked(&p.login, &p.kind) && order(p) <= order(this))
        .collect();
    pulls.sort_by_key(order);
    pulls
}

fn level(merged: usize) -> (&'static Level, Option<&'static Level>) {
    let next = LEVELS.iter().position(|l| l.merged > merged);
    let reached = next.unwrap_or(LEVELS.len()).saturating_sub(1);
    (&LEVELS[reached], next.map(|i| &LEVELS[i]))
}

/// Their place among the people to thank, by first merge.
fn contributor_number(history: &[Merged], login: &str) -> usize {
    let mut seen: Vec<&str> = Vec::new();
    for p in history {
        if !seen.iter().any(|s| s.eq_ignore_ascii_case(&p.login)) {
            seen.push(&p.login);
        }
        if p.login.eq_ignore_ascii_case(login) {
            break;
        }
    }
    seen.len()
}

fn has_stamp(p: &Merged, stamp: &Stamp) -> bool {
    p.labels.iter().any(|l| stamp.labels.contains(&l.as_str()))
}

fn pull_requests(n: usize) -> String {
    format!("{n} merged pull request{}", if n == 1 { "" } else { "s" })
}

fn comment(repo: &str, history: &[Merged], this: &Merged, own: &[&str]) -> String {
    let login = &this.login;
    let theirs: Vec<&Merged> = history.iter().filter(|p| p.login.eq_ignore_ascii_case(login)).collect();
    let merged = theirs.len();
    let (now, next) = level(merged);
    let levelled_up = now.merged == merged;

    let mut parts = vec![format!("### Merged. Thank you, @{login}! 🎉")];
    if levelled_up {
        parts.push(badge(repo, now, login));
    }
    parts.push(if merged == 1 {
        format!(
            "Your first merged pull request makes you Rustyard's **contributor no. {}** and a **{}** in the crew. Your picture joins the [contributors]({SITE}/about/#thanks) soon.",
            contributor_number(history, login),
            now.name
        )
    } else if levelled_up {
        format!(
            "**Level up!** {} make you a **{}**.",
            pull_requests(merged),
            now.name
        )
    } else {
        format!("That makes {}, {}.", pull_requests(merged), now.name)
    });

    let (mut card, mut fresh) = (Vec::new(), Vec::new());
    for stamp in &STAMPS {
        if !theirs.iter().any(|p| has_stamp(p, stamp)) {
            continue;
        }
        card.push(stamp.icon);
        if !theirs[..merged - 1].iter().any(|p| has_stamp(p, stamp)) {
            fresh.push(format!("- {} **{}**: {}", stamp.icon, stamp.name, stamp.did));
        }
    }
    if !fresh.is_empty() {
        parts.push(format!(
            "New on your stamp card:\n\n{}\n\n{} {} of {} stamps",
            fresh.join("\n"),
            card.concat(),
            card.len(),
            STAMPS.len()
        ));
    }

    if !own.is_empty() {
        let badges: Vec<String> = own
            .iter()
            .map(|id| format!("[![Listed on Rustyard]({SITE}/badge.svg)]({SITE}/apps/{id}/)"))
            .collect();
        parts.push(format!(
            "**Your {} on Rustyard.** Add this badge to the README, so people find it there:\n\n![Listed on Rustyard]({SITE}/badge.svg)\n\n```markdown\n{}\n```",
            if own.len() == 1 { "app is" } else { "apps are" },
            badges.join("\n")
        ));
    }

    let guide = format!("https://github.com/{repo}/blob/main/CONTRIBUTING.md#crew-levels-and-stamps");
    parts.push(match next {
        Some(next) => format!(
            "{} more to **{}**. [How levels and stamps work]({guide})",
            next.merged - merged,
            next.name
        ),
        None => format!("That is the top level. [How levels and stamps work]({guide})"),
    });

    parts.push(format!(
        "<details><summary>Put your {} badge on your GitHub profile</summary>\n\n```markdown\n{}\n```\n\n</details>",
        now.name,
        badge(repo, now, login)
    ));
    parts.join("\n\n") + "\n"
}

fn badge(repo: &str, level: &Level, login: &str) -> String {
    format!(
        "[![Rustyard crew: {}]({SITE}/crew/{}.svg)](https://github.com/{repo}/pulls?q=is%3Apr+is%3Amerged+author%3A{login})",
        level.name, level.slug
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merged(number: u64, login: &str, labels: &[&str]) -> Merged {
        Merged {
            number,
            login: login.into(),
            kind: "User".into(),
            merged_at: format!("2026-12-20T00:00:{number:02}Z"),
            labels: labels.iter().map(|l| l.to_string()).collect(),
        }
    }

    fn comment_on_last(pulls: &[Merged], own: &[&str]) -> String {
        let this = pulls.last().unwrap();
        comment(REPO, &history(this, pulls.iter().cloned()), this, own)
    }

    #[test]
    fn a_first_merge_gets_a_number_a_badge_and_stamps() {
        let pulls = [
            merged(1, "mskre", &["bug"]),
            merged(2, "erkamyaman", &["new app"]),
            merged(3, "Squirreljetpack", &["new app", "10k+ stars"]),
        ];
        assert_eq!(
            comment_on_last(&pulls, &["cyst"]),
            "### Merged. Thank you, @Squirreljetpack! 🎉

[![Rustyard crew: Deckhand](https://rustyard.store/crew/deckhand.svg)](https://github.com/rustyardorg/rustyard/pulls?q=is%3Apr+is%3Amerged+author%3ASquirreljetpack)

Your first merged pull request makes you Rustyard's **contributor no. 2** and a **Deckhand** in the crew. Your picture joins the [contributors](https://rustyard.store/about/#thanks) soon.

New on your stamp card:

- 📦 **Cargo**: added an app
- 🐋 **Heavy lift**: added an app with 1,000 stars or more

📦🐋 2 of 8 stamps

**Your app is on Rustyard.** Add this badge to the README, so people find it there:

![Listed on Rustyard](https://rustyard.store/badge.svg)

```markdown
[![Listed on Rustyard](https://rustyard.store/badge.svg)](https://rustyard.store/apps/cyst/)
```

2 more to **Rigger**. [How levels and stamps work](https://github.com/rustyardorg/rustyard/blob/main/CONTRIBUTING.md#crew-levels-and-stamps)

<details><summary>Put your Deckhand badge on your GitHub profile</summary>

```markdown
[![Rustyard crew: Deckhand](https://rustyard.store/crew/deckhand.svg)](https://github.com/rustyardorg/rustyard/pulls?q=is%3Apr+is%3Amerged+author%3ASquirreljetpack)
```

</details>
"
        );
    }

    #[test]
    fn a_merge_that_earns_nothing_new_stays_short() {
        let pulls = [
            merged(1, "ZeroTrustZein", &["bug"]),
            merged(2, "zerotrustzein", &["bug"]),
            merged(3, "ZeroTrustZein", &["bug"]),
            merged(4, "ZeroTrustZein", &["bug"]),
        ];
        assert_eq!(
            comment_on_last(&pulls, &[]),
            "### Merged. Thank you, @ZeroTrustZein! 🎉

That makes 4 merged pull requests, Rigger.

6 more to **Crane operator**. [How levels and stamps work](https://github.com/rustyardorg/rustyard/blob/main/CONTRIBUTING.md#crew-levels-and-stamps)

<details><summary>Put your Rigger badge on your GitHub profile</summary>

```markdown
[![Rustyard crew: Rigger](https://rustyard.store/crew/rigger.svg)](https://github.com/rustyardorg/rustyard/pulls?q=is%3Apr+is%3Amerged+author%3AZeroTrustZein)
```

</details>
"
        );
    }

    #[test]
    fn a_new_level_and_a_new_stamp_are_called_out() {
        let pulls = [
            merged(1, "erkamyaman", &["new app"]),
            merged(2, "erkamyaman", &["new app"]),
            merged(3, "erkamyaman", &["new app", "bug"]),
        ];
        let text = comment_on_last(&pulls, &[]);
        assert!(text.contains("**Level up!** 3 merged pull requests make you a **Rigger**."));
        assert!(text.contains("New on your stamp card:\n\n- 🔧 **Wrench**: fixed a bug\n\n📦🔧 2 of 8 stamps"));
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
    fn a_comment_made_later_counts_only_what_was_merged_before_it() {
        let this = merged(5, "erkamyaman", &["bug"]);
        let listed = [
            merged(9, "erkamyaman", &["bug"]),
            merged(4, "erkamyaman", &["bug"]),
            merged(3, "dependabot[bot]", &[]),
        ];
        let numbers: Vec<u64> = history(&this, listed.into_iter()).iter().map(|p| p.number).collect();
        assert_eq!(numbers, [4, 5]);
    }

    #[test]
    fn reads_what_gh_prints() {
        assert_eq!(
            parse_merged("7\terkamyaman\tUser\t2026-12-20T00:00:07Z\tnew app,0-100 stars\tAdd x"),
            Some(merged(7, "erkamyaman", &["new app", "0-100 stars"]))
        );
        assert_eq!(
            parse_merged("7\terkamyaman\tUser\t2026-12-20T00:00:07Z\t\tAdd x"),
            Some(merged(7, "erkamyaman", &[]))
        );
        assert_eq!(parse_merged("garbage"), None);
    }

    #[test]
    fn a_registry_title_is_no_feature_but_can_fix_a_bug() {
        let labels = |title: &str| {
            parse_merged(&format!(
                "7\terkamyaman\tUser\t2026-12-20T00:00:07Z\tregistry,enhancement,bug\t{title}"
            ))
            .unwrap()
            .labels
        };
        assert_eq!(labels("fix(registry): correct a download"), ["registry", "bug"]);
        assert_eq!(labels("fix: read (registry): notes").len(), 3);
    }

    #[test]
    fn the_contributors_link_has_its_section() {
        let about = include_str!("../../core/src/bin/rustyard-site/about.rs");
        assert!(about.contains(r#"<section id="thanks" class="block contributors">"#));
    }

    #[test]
    fn only_the_apps_makers_get_its_badge() {
        let added = [
            ("cyst", "squirreljetpack"),
            ("zed", "zed-industries"),
            ("eza", "eza-community"),
        ];
        assert_eq!(own_apps(&added, "Squirreljetpack", ""), ["cyst"]);
        assert_eq!(own_apps(&added, "someone", "Zed-Industries\nother"), ["zed"]);
        assert!(own_apps(&added, "someone", "").is_empty());
    }

    #[test]
    fn reads_added_apps_with_names_an_app_can_have() {
        assert_eq!(
            parse_added("registry/apps/pulse-map.toml\tddsha441981"),
            Some(("pulse-map", "ddsha441981"))
        );
        assert_eq!(parse_added("registry/apps/a](https://example.com).toml\tx"), None);
    }

    #[test]
    fn every_stamp_uses_labels_triage_sets_and_is_in_the_guide() {
        let triage = include_str!("../../../.github/workflows/triage.yml");
        let guide = include_str!("../../../CONTRIBUTING.md");
        for stamp in &STAMPS {
            for label in stamp.labels {
                assert!(triage.contains(&format!("\"{label}\"")), "{label}");
            }
            assert!(
                guide.contains(&format!("| {} {} |", stamp.icon, stamp.name)),
                "{}",
                stamp.name
            );
        }
        for level in LEVELS {
            assert!(
                guide.contains(&format!("| {} | {} |", level.name, level.merged)),
                "{}",
                level.name
            );
        }
    }
}
