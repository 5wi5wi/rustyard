use crate::release_thanks::REPO;
use rustyard_core::crew::{Level, MERGED_JQ, Merged, STAMPS, is_thanked, level};
use std::collections::BTreeMap;
use std::process::Command;

const SITE: &str = "https://rustyard.store";

pub fn run(number: &str) -> Result<(), String> {
    let number: u64 = number.parse().map_err(|_| format!("not a number: {number}"))?;
    let repo = std::env::var("GITHUB_REPOSITORY").unwrap_or_else(|_| REPO.to_string());
    let this = gh(&format!("repos/{repo}/pulls/{number}"), MERGED_JQ)?;
    let Some(this) = this.lines().find_map(Merged::parse) else {
        return Ok(());
    };
    if !is_thanked(&this.login, &this.kind) {
        return Ok(());
    }
    let listed = gh(
        &format!("repos/{repo}/pulls?state=closed&base=main&per_page=100"),
        &format!(".[] | {MERGED_JQ}"),
    )?;
    let history = history(&this, listed.lines().filter_map(Merged::parse));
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

fn parse_added(line: &str) -> Option<(&str, &str)> {
    let (file, owner) = line.split_once('\t')?;
    let id = file.strip_prefix("registry/apps/")?.strip_suffix(".toml")?;
    id.chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        .then_some((id, owner))
}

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

// EXTERNAL: GitHub's list of pull requests can lag behind a merge.
fn history(this: &Merged, listed: impl Iterator<Item = Merged>) -> Vec<Merged> {
    let mut by_number: BTreeMap<u64, Merged> = listed.map(|p| (p.number, p)).collect();
    by_number.insert(this.number, this.clone());
    let order = |p: &Merged| (p.merged_at.clone(), p.number);
    let mut pulls: Vec<Merged> = by_number.into_values().filter(|p| order(p) <= order(this)).collect();
    pulls.sort_by_key(order);
    pulls
}

fn contributor_number(history: &[Merged], login: &str) -> usize {
    let mut seen: Vec<&str> = Vec::new();
    for p in history.iter().filter(|p| is_thanked(&p.login, &p.kind)) {
        if !seen.iter().any(|s| s.eq_ignore_ascii_case(&p.login)) {
            seen.push(&p.login);
        }
        if p.login.eq_ignore_ascii_case(login) {
            break;
        }
    }
    seen.len()
}

fn pull_requests(n: usize) -> String {
    format!("{n} merged pull request{}", if n == 1 { "" } else { "s" })
}

fn comment(repo: &str, history: &[Merged], this: &Merged, own: &[&str]) -> String {
    let login = &this.login;
    let theirs: Vec<&Merged> = history.iter().filter(|p| p.is_by(login)).collect();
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
    let before = &history[..history.len() - 1];
    for stamp in &STAMPS {
        if !history.iter().any(|p| stamp.is_earned_by(login, p)) {
            continue;
        }
        card.push(stamp.icon);
        if !before.iter().any(|p| stamp.is_earned_by(login, p)) {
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

    if this.changes_rustyard() && !theirs[..merged - 1].iter().any(|p| p.changes_rustyard()) {
        parts.push(format!(
            "**You are a Rustyard MVP.** You improved Rustyard itself. The five with the most changes to it lead the [contributors]({SITE}/about/#thanks)."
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
    use rustyard_core::crew::LEVELS;

    fn merged(number: u64, login: &str, labels: &[&str]) -> Merged {
        Merged {
            number,
            login: login.into(),
            kind: "User".into(),
            merged_at: format!("2026-12-20T00:00:{number:02}Z"),
            labels: labels.iter().map(|l| l.to_string()).collect(),
            ideas: Vec::new(),
            title: "Change something".into(),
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

📦🐋 2 of 9 stamps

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
        assert!(
            text.contains("New on your stamp card:\n\n- 🔧 **Wrench**: fixed a bug in Rustyard\n\n📦🔧 2 of 9 stamps")
        );
        assert!(!text.contains("MVP"));
    }

    #[test]
    fn the_first_change_to_rustyard_itself_makes_an_mvp() {
        let pulls = [
            merged(1, "iamdarkle", &["new app"]),
            merged(2, "iamdarkle", &["bug"]),
            merged(3, "iamdarkle", &["bug"]),
        ];
        assert!(comment_on_last(&pulls[..2], &[]).contains("**You are a Rustyard MVP.**"));
        assert!(!comment_on_last(&pulls, &[]).contains("MVP"));
    }

    #[test]
    fn an_idea_the_team_built_is_on_the_card() {
        let mut built = merged(1, "mskre", &["enhancement"]);
        built.ideas = vec!["erkamyaman".into()];
        let pulls = [built, merged(2, "erkamyaman", &["bug"])];
        let text = comment_on_last(&pulls, &[]);
        assert!(text.contains("**contributor no. 1**"), "{text}");
        assert!(text.contains("🔧💡 2 of 9 stamps"), "{text}");
        assert!(!text.contains("**Idea**"), "not new with this merge: {text}");
    }

    #[test]
    fn the_site_workflow_saves_pull_requests_the_same_way() {
        assert!(include_str!("../../../.github/workflows/site.yml").contains(MERGED_JQ));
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
        assert_eq!(numbers, [3, 4, 5]);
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
