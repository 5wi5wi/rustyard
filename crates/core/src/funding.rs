//! Donation links from a repository's GitHub funding file (`FUNDING.yml`).
//!
//! The file belongs to the project, so the links point where its makers
//! want money to go. Rustyard only shows them; it never handles the money.
//! The file is a small, flat YAML document; this reads the part of YAML it
//! uses (`key: value`, `key: [a, b]` and `- item` lists) and skips anything
//! else, so a malformed entry costs that entry only.

use serde::{Deserialize, Serialize};

/// Where GitHub looks for the file in a repository, in its order.
pub const PATHS: [&str; 3] = [".github/FUNDING.yml", "FUNDING.yml", "docs/FUNDING.yml"];

/// The most links kept for one application.
pub const MAX_LINKS: usize = 8;

/// One place to give money to a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// The platform, as people know it: "GitHub Sponsors", "Liberapay".
    pub label: String,
    /// Always https.
    pub url: String,
}

impl Link {
    /// Safe to open and to show: https, no spaces, quotes or control
    /// characters, and a short readable label.
    pub fn is_valid(&self) -> bool {
        is_https_url(&self.url)
            && !self.label.trim().is_empty()
            && self.label.chars().count() <= 64
            && !self.label.chars().any(crate::manifest::hides_text)
    }
}

/// The links in a `FUNDING.yml`, in the file's order, without duplicates.
pub fn parse(text: &str) -> Vec<Link> {
    let mut links: Vec<Link> = Vec::new();
    for (key, values) in entries(text) {
        let several = values.len() > 1;
        for v in values {
            let Some(link) = link(&key, &v, several) else {
                continue;
            };
            if links.len() < MAX_LINKS && !links.iter().any(|l| l.url == link.url) {
                links.push(link);
            }
        }
    }
    links
}

/// Top-level keys with their values: one for a scalar, several for a list.
fn entries(text: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    // The key whose value is a block list (`key:` then `- item` lines).
    let mut open: Option<usize> = None;
    for raw in text.lines() {
        let line = strip_comment(raw);
        if line.trim().is_empty() {
            continue;
        }
        let indented = line.starts_with([' ', '\t']);
        let body = line.trim();
        if let Some(item) = body.strip_prefix('-').filter(|_| indented || open.is_some()) {
            if let Some(i) = open {
                out[i].1.extend(scalar(item));
            }
            continue;
        }
        open = None;
        if indented {
            continue;
        }
        let Some((key, value)) = body.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        let values = if value.is_empty() {
            open = Some(out.len());
            Vec::new()
        } else if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            inner.split(',').filter_map(scalar).collect()
        } else {
            scalar(value).into_iter().collect()
        };
        out.push((key, values));
    }
    out
}

/// The line without a `#` comment. A `#` starts one at the start of the
/// line or after a space, outside quotes, as in YAML.
fn strip_comment(line: &str) -> &str {
    let mut quote = None;
    let mut prev = ' ';
    for (i, c) in line.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if c == q => quote = None,
            (None, '#') if prev == ' ' || prev == '\t' => return &line[..i],
            _ => {}
        }
        prev = c;
    }
    line
}

/// A plain or quoted value. `None` for empty and null.
fn scalar(s: &str) -> Option<String> {
    let s = s.trim();
    let s = ['"', '\'']
        .iter()
        .find_map(|q| s.strip_prefix(*q).and_then(|v| v.strip_suffix(*q)))
        .unwrap_or(s)
        .trim();
    (!s.is_empty() && !matches!(s, "~" | "null" | "Null" | "NULL")).then(|| s.to_string())
}

/// The link for one value of `key`. `several`: the key lists more than
/// one, so the label names each.
fn link(key: &str, value: &str, several: bool) -> Option<Link> {
    let (label, url) = match key {
        "custom" => {
            let url = custom_url(value)?;
            return Some(Link {
                label: custom_label(&url),
                url,
            });
        }
        "github" => (
            "GitHub Sponsors",
            format!("https://github.com/sponsors/{}", name(value)?),
        ),
        "open_collective" => (
            "Open Collective",
            format!("https://opencollective.com/{}", name(value)?),
        ),
        "liberapay" => ("Liberapay", format!("https://liberapay.com/{}", name(value)?)),
        "ko_fi" => ("Ko-fi", format!("https://ko-fi.com/{}", name(value)?)),
        "patreon" => ("Patreon", format!("https://www.patreon.com/{}", name(value)?)),
        "buy_me_a_coffee" => ("Buy Me a Coffee", format!("https://buymeacoffee.com/{}", name(value)?)),
        "polar" => ("Polar", format!("https://polar.sh/{}", name(value)?)),
        "thanks_dev" => ("thanks.dev", format!("https://thanks.dev/{}", path(value)?)),
        "tidelift" => (
            "Tidelift",
            format!("https://tidelift.com/funding/github/{}", path(value)?),
        ),
        "community_bridge" => (
            "LFX Mentorship",
            format!("https://funding.communitybridge.org/projects/{}", name(value)?),
        ),
        "issuehunt" => ("IssueHunt", format!("https://issuehunt.io/r/{}", name(value)?)),
        "lfx_crowdfunding" => (
            "LFX Crowdfunding",
            format!("https://crowdfunding.lfx.linuxfoundation.org/projects/{}", name(value)?),
        ),
        _ => return None,
    };
    let label = if several {
        format!("{label} ({})", value.trim_start_matches('@'))
    } else {
        label.to_string()
    };
    Some(Link { label, url })
}

/// A user or project name: letters, digits, `-`, `_` and `.`.
fn name(v: &str) -> Option<&str> {
    let v = v.trim_start_matches('@');
    let ok = !v.is_empty()
        && v.len() <= 100
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && v.chars().any(|c| c.is_ascii_alphanumeric());
    ok.then_some(v)
}

/// Names separated by `/`, as Tidelift's `npm/babel` or thanks.dev's `u/gh/octocat`.
fn path(v: &str) -> Option<&str> {
    (v.split('/')
        .all(|p| name(p).is_some_and(|n| n == p) && p != "." && p != ".."))
    .then_some(v)
}

/// A `custom` entry as an https URL. GitHub accepts it without a scheme
/// (`paypal.me/octocat`); other schemes, http included, are refused.
fn custom_url(v: &str) -> Option<String> {
    let url = if v.contains("://") {
        v.to_string()
    } else if v
        .split('/')
        .next()
        .is_some_and(|host| host.contains('.') && !host.contains(':'))
    {
        format!("https://{v}")
    } else {
        return None;
    };
    is_https_url(&url).then_some(url)
}

/// An https URL with a host and nothing that could break out of an HTML
/// attribute or hide text.
pub fn is_https_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    url.len() <= 300
        && !host.is_empty()
        && !host.contains('@')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':'))
        && !url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '\\' | '`'))
}

/// A readable name for a custom link: the service, else the site.
fn custom_label(url: &str) -> String {
    let host = url
        .trim_start_matches("https://")
        .split(['/', '?', '#', ':'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let host = host.trim_start_matches("www.");
    let known = [
        ("paypal.me", "PayPal"),
        ("paypal.com", "PayPal"),
        ("opencollective.com", "Open Collective"),
        ("liberapay.com", "Liberapay"),
        ("ko-fi.com", "Ko-fi"),
        ("patreon.com", "Patreon"),
        ("buymeacoffee.com", "Buy Me a Coffee"),
        ("polar.sh", "Polar"),
        ("github.com", "GitHub Sponsors"),
        ("donate.stripe.com", "Stripe"),
        ("buy.stripe.com", "Stripe"),
    ];
    known
        .iter()
        .find(|(h, _)| host == *h)
        .map(|(_, l)| l.to_string())
        .unwrap_or_else(|| host.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(text: &str) -> Vec<String> {
        parse(text).into_iter().map(|l| l.url).collect()
    }

    #[test]
    fn every_platform_github_documents_maps_to_its_page() {
        let text = "\
github: octocat
patreon: octo
open_collective: octo-coll
ko_fi: octo_ko
tidelift: npm/octo-package
community_bridge: octo-project
liberapay: octo.lp
issuehunt: octo-hunt
lfx_crowdfunding: octo-lfx
polar: octo-polar
buy_me_a_coffee: octo-coffee
thanks_dev: u/gh/octocat
custom: https://example.com/donate
";
        let links = parse(text);
        let pairs: Vec<(&str, &str)> = links.iter().map(|l| (l.label.as_str(), l.url.as_str())).collect();
        assert_eq!(pairs.len(), MAX_LINKS);
        assert_eq!(
            pairs,
            [
                ("GitHub Sponsors", "https://github.com/sponsors/octocat"),
                ("Patreon", "https://www.patreon.com/octo"),
                ("Open Collective", "https://opencollective.com/octo-coll"),
                ("Ko-fi", "https://ko-fi.com/octo_ko"),
                ("Tidelift", "https://tidelift.com/funding/github/npm/octo-package"),
                (
                    "LFX Mentorship",
                    "https://funding.communitybridge.org/projects/octo-project"
                ),
                ("Liberapay", "https://liberapay.com/octo.lp"),
                ("IssueHunt", "https://issuehunt.io/r/octo-hunt"),
            ]
        );
        let rest = "polar: p\nbuy_me_a_coffee: b\nthanks_dev: u/gh/octocat\nlfx_crowdfunding: l\n";
        assert_eq!(
            urls(rest),
            [
                "https://polar.sh/p",
                "https://buymeacoffee.com/b",
                "https://thanks.dev/u/gh/octocat",
                "https://crowdfunding.lfx.linuxfoundation.org/projects/l",
            ]
        );
    }

    #[test]
    fn github_s_template_with_its_comments_and_empty_entries_gives_only_the_filled_ones() {
        // The file GitHub suggests, with two entries filled in.
        let text = "# These are supported funding model platforms

github: [octocat, surftocat] # Replace with up to 4 GitHub Sponsors-enabled usernames e.g., [user1, user2]
patreon: # Replace with a single Patreon username
open_collective: # Replace with a single Open Collective username
ko_fi: # Replace with a single Ko-fi username
tidelift: # Replace with a single Tidelift platform-name/package-name e.g., npm/babel
community_bridge: # Replace with a single Community Bridge project-name e.g., cloud-foundry
liberapay: 'octo' # Replace with a single Liberapay username
issuehunt: # Replace with a single IssueHunt username
lfx_crowdfunding: # Replace with a single LFX Crowdfunding project-name e.g., cloud-foundry
polar: # Replace with a single Polar username
buy_me_a_coffee: # Replace with a single Buy Me a Coffee username
thanks_dev: # Replace with a single thanks.dev username
custom: # Replace with up to 4 custom sponsorship URLs e.g., ['link1', 'link2']
";
        let links = parse(text);
        let labels: Vec<&str> = links.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(
            labels,
            ["GitHub Sponsors (octocat)", "GitHub Sponsors (surftocat)", "Liberapay"]
        );
        assert_eq!(links[1].url, "https://github.com/sponsors/surftocat");
        assert_eq!(links[2].url, "https://liberapay.com/octo");
    }

    #[test]
    fn block_lists_and_quoted_values_are_read() {
        let text = "github:\n  - \"octocat\"\n  - '@hubot'\ncustom:\n- https://paypal.me/octocat\n- \"https://example.org/give#now\"\nko_fi: ~\n";
        let links = parse(text);
        let pairs: Vec<(&str, &str)> = links.iter().map(|l| (l.label.as_str(), l.url.as_str())).collect();
        assert_eq!(
            pairs,
            [
                ("GitHub Sponsors (octocat)", "https://github.com/sponsors/octocat"),
                ("GitHub Sponsors (hubot)", "https://github.com/sponsors/hubot"),
                ("PayPal", "https://paypal.me/octocat"),
                ("example.org", "https://example.org/give#now"),
            ]
        );
    }

    #[test]
    fn custom_links_must_be_https() {
        let text = "custom: [\"http://example.com/a\", \"javascript:alert(1)\", \"paypal.me/octo\", \"https://ok.example/x\", \"https://bad.example/\\\"onclick\", \"https:///nohost\"]\n";
        assert_eq!(urls(text), ["https://paypal.me/octo", "https://ok.example/x"]);
    }

    #[test]
    fn names_that_could_change_the_url_are_refused() {
        let text = "github: ../evil\npatreon: a/b\nliberapay: \"x?y=1\"\nko_fi: ok\ntidelift: npm/../x\nthanks_dev: u/gh/fine\n";
        assert_eq!(urls(text), ["https://ko-fi.com/ok", "https://thanks.dev/u/gh/fine"]);
    }

    #[test]
    fn malformed_files_give_what_can_be_read() {
        assert!(parse("").is_empty());
        assert!(parse("not yaml at all\n{{{\n").is_empty());
        assert_eq!(
            urls("unknown: x\n  nested: y\ngithub: a\n"),
            ["https://github.com/sponsors/a"]
        );
        // The same link twice is shown once.
        assert_eq!(
            urls("github: a\ncustom: https://github.com/sponsors/a\n"),
            ["https://github.com/sponsors/a"]
        );
    }

    #[test]
    fn a_link_is_valid_only_when_https_with_a_plain_label() {
        let ok = Link {
            label: "Liberapay".into(),
            url: "https://liberapay.com/a".into(),
        };
        assert!(ok.is_valid());
        assert!(
            !Link {
                url: "http://liberapay.com/a".into(),
                ..ok.clone()
            }
            .is_valid()
        );
        assert!(
            !Link {
                label: " ".into(),
                ..ok.clone()
            }
            .is_valid()
        );
        assert!(
            !Link {
                label: "a\u{202e}b".into(),
                ..ok
            }
            .is_valid()
        );
    }
}
