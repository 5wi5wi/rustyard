#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Person {
    pub name: &'static str,
    pub linkedin: Option<&'static str>,
    pub github: &'static str,
    pub login: &'static str,
}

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

pub const EMPLOYER: (&str, &str) = ("Wybe Robotics", "https://wybe.me");

pub const ROLE: &str = "AI engineer";

pub fn summary() -> String {
    format!(
        "Rustyard is a team effort by {}, AI engineers at {}. They started the project together in December 2026.",
        names(),
        EMPLOYER.0
    )
}

pub fn names() -> String {
    let names: Vec<&str> = PEOPLE.iter().map(|p| p.name).collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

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
