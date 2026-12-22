//! Who makes Rustyard: one list for the website's About page and the app's
//! Settings, so the names and links are the same everywhere.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Person {
    pub name: &'static str,
    /// Their LinkedIn profile, when we have it confirmed.
    pub linkedin: Option<&'static str>,
    pub github: &'static str,
    /// GitHub login, as shown on the contributors page.
    pub login: &'static str,
}

/// In the order credited.
pub const PEOPLE: [Person; 3] = [
    Person {
        name: "Einar Holt",
        linkedin: Some("https://www.linkedin.com/in/einarholt"),
        github: "https://github.com/byggmesterPRO",
        login: "byggmesterPRO",
    },
    Person {
        name: "Mikkel Skretteberg",
        linkedin: Some("https://www.linkedin.com/in/mikkelskretteberg/"),
        github: "https://github.com/mskre",
        login: "mskre",
    },
    Person {
        name: "Oscar Westbye",
        linkedin: Some("https://www.linkedin.com/in/oscar-gangstad-westbye-3b2831250/"),
        github: "https://github.com/Oscar-west",
        login: "Oscar-west",
    },
];

/// Where all three work, and its website.
pub const EMPLOYER: (&str, &str) = ("Wybe Robotics", "https://wybe.me");

pub const ROLE: &str = "AI engineer";

/// The credit in one sentence, the same on the website and in the app.
pub fn summary() -> String {
    format!(
        "Rustyard is a team effort by {}, AI engineers at {}. They started the project together in December 2026.",
        names(),
        EMPLOYER.0
    )
}

/// "Einar Holt, Mikkel Skretteberg and Oscar Westbye".
pub fn names() -> String {
    let names: Vec<&str> = PEOPLE.iter().map(|p| p.name).collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_as_a_list() {
        assert_eq!(names(), "Einar Holt, Mikkel Skretteberg and Oscar Westbye");
    }

    #[test]
    fn the_credit_says_the_team_started_it_together() {
        assert_eq!(
            summary(),
            "Rustyard is a team effort by Einar Holt, Mikkel Skretteberg and Oscar Westbye, AI engineers at Wybe Robotics. They started the project together in December 2026."
        );
    }

    #[test]
    fn links_are_https_profiles() {
        for p in PEOPLE {
            assert!(p.github.starts_with("https://github.com/") && p.github.ends_with(p.login));
            if let Some(l) = p.linkedin {
                assert!(l.starts_with("https://www.linkedin.com/in/"), "{l}");
            }
        }
    }
}
