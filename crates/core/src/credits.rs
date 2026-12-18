//! Who makes Rustyard: one list for the website's About page and the app's
//! Settings, so the names and links are the same everywhere.

/// A person behind Rustyard and the profiles that are theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Person {
    pub name: &'static str,
    /// Their LinkedIn profile, when we have it confirmed.
    pub linkedin: Option<&'static str>,
    pub github: &'static str,
    /// GitHub login, as shown on the contributors page.
    pub login: &'static str,
}

/// In the order credited. Einar Holt started Rustyard and wrote most of it.
pub const PEOPLE: [Person; 3] = [
    Person {
        name: "Einar Holt",
        linkedin: Some("https://www.linkedin.com/in/einarholt"),
        github: "https://github.com/byggmesterPRO",
        login: "byggmesterPRO",
    },
    Person {
        name: "Oscar Westbye",
        linkedin: Some("https://www.linkedin.com/in/oscar-gangstad-westbye-3b2831250/"),
        github: "https://github.com/Oscar-west",
        login: "Oscar-west",
    },
    Person {
        name: "Mikkel Skretteberg",
        linkedin: Some("https://www.linkedin.com/in/mikkelskretteberg/"),
        github: "https://github.com/mskre",
        login: "mskre",
    },
];

/// "Einar Holt, Oscar Westbye and Mikkel Skretteberg".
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
        assert_eq!(names(), "Einar Holt, Oscar Westbye and Mikkel Skretteberg");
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
