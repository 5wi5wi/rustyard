//! The store a registry belongs to. The same tools build more than one:
//! a registry with a `store.toml` says which store it is and which language
//! its apps are written in. Without one it is Rustyard's own.

use crate::{Error, Result, bail};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const FILE: &str = "store.toml";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Store {
    pub id: String,
    pub name: String,
    pub site: String,
    pub repository: String,
    pub language: Language,
}

/// The language a store's apps are written in, and how to measure it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Language {
    pub name: String,
    /// GitHub's names for the languages that count as this one.
    pub github: Vec<String>,
    /// Extensions, without the dot, of source files GitHub's language
    /// statistics leave out.
    #[serde(default)]
    pub extensions: Vec<String>,
    /// A file in the registry with a table for each app a maintainer has
    /// confirmed is written in this language, for one that statistics cannot
    /// tell from another. Only those apps are listed.
    #[serde(default)]
    pub confirmed_in: Option<String>,
    #[serde(skip)]
    confirmed: BTreeSet<String>,
}

impl Default for Store {
    fn default() -> Self {
        Store {
            id: "rustyard".into(),
            name: "Rustyard".into(),
            site: crate::api::SITE.into(),
            repository: "https://github.com/rustyardorg/rustyard".into(),
            language: Language {
                name: "Rust".into(),
                github: vec!["Rust".into()],
                extensions: Vec::new(),
                confirmed_in: None,
                confirmed: BTreeSet::new(),
            },
        }
    }
}

impl Store {
    pub fn read(registry: &Path) -> Result<Store> {
        let text = match std::fs::read_to_string(registry.join(FILE)) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Store::default()),
            Err(e) => bail!("{FILE}: {e}"),
        };
        let mut store: Store = toml::from_str(&text).map_err(|e| Error::new(format!("{FILE}: {e}")))?;
        store.check()?;
        if let Some(file) = &store.language.confirmed_in {
            let at = |e: String| Error::new(format!("{file}: {e}"));
            let text = std::fs::read_to_string(registry.join(file)).map_err(|e| at(e.to_string()))?;
            let table: toml::Table = toml::from_str(&text).map_err(|e| at(e.to_string()))?;
            store.language.confirmed = table.into_iter().map(|(id, _)| id).collect();
        }
        Ok(store)
    }

    pub fn is_rustyard(&self) -> bool {
        self.id == Store::default().id
    }

    fn check(&self) -> Result<()> {
        if !crate::manifest::is_valid_id(&self.id) {
            bail!("{FILE}: invalid id `{}`", self.id);
        }
        if self.name.trim().is_empty() || self.language.name.trim().is_empty() {
            bail!("{FILE}: `name` is empty");
        }
        for (field, url) in [("site", &self.site), ("repository", &self.repository)] {
            if !url.starts_with("https://") || url.ends_with('/') {
                bail!("{FILE}: `{field}` must be an https:// address with no / at the end");
            }
        }
        if self.language.github.is_empty() && self.language.extensions.is_empty() {
            bail!("{FILE}: `language` needs `github` names or file `extensions` to measure");
        }
        Ok(())
    }
}

pub const MIN_PERCENT: u8 = 30;

/// How much of a repository is in the store's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Share {
    /// It is the largest language.
    Main,
    /// Another language is larger: listed as "Partly Rust".
    Partial,
}

impl Language {
    /// Whether a maintainer has to confirm each app, and has not for `app`.
    pub fn unconfirmed(&self, app: &str) -> bool {
        self.confirmed_in.is_some() && !self.confirmed.contains(app)
    }

    /// GitHub's bytes per language with everything that counts as this one
    /// under its name. `files` are the repository's paths and sizes, needed
    /// only for [`Language::extensions`].
    pub fn tally(&self, languages: BTreeMap<String, u64>, files: &[(String, u64)]) -> BTreeMap<String, u64> {
        let known_to_github = languages.contains_key(&self.name);
        let mut tally = BTreeMap::new();
        for (name, bytes) in languages {
            let name = if self.github.contains(&name) {
                self.name.clone()
            } else {
                name
            };
            *tally.entry(name).or_default() += bytes;
        }
        if !known_to_github {
            let bytes: u64 = files
                .iter()
                .filter(|(path, _)| self.has_extension(path))
                .map(|(_, size)| size)
                .sum();
            if bytes > 0 {
                *tally.entry(self.name.clone()).or_default() += bytes;
            }
        }
        tally
    }

    fn has_extension(&self, path: &str) -> bool {
        Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| self.extensions.iter().any(|known| known == e))
    }

    /// This language's share of the code in percent and whether `app`
    /// qualifies: it must be at least [`MIN_PERCENT`] and the largest or
    /// second largest language, unless a maintainer confirmed the app.
    /// Otherwise the reason it does not.
    pub fn share(&self, app: &str, tally: &BTreeMap<String, u64>) -> std::result::Result<(u8, Share), String> {
        let name = &self.name;
        if let Some(file) = self.confirmed_in.as_deref().filter(|_| self.unconfirmed(app)) {
            return Err(format!("not confirmed as written in {name}: add it to {file}"));
        }
        let total: u64 = tally.values().sum();
        let own = tally.get(name).copied().unwrap_or(0);
        let percent = (own * 100).checked_div(total).unwrap_or(0) as u8;
        let mut larger: Vec<(&str, u64)> = tally
            .iter()
            .filter(|(_, b)| **b > own)
            .map(|(l, b)| (l.as_str(), *b))
            .collect();
        larger.sort_by_key(|a| std::cmp::Reverse(a.1));
        let confirmed = self.confirmed.contains(app);
        let share = match larger.len() {
            _ if own == 0 => None,
            0 => Some(Share::Main),
            1 => Some(Share::Partial),
            _ => confirmed.then_some(Share::Partial),
        };
        match share {
            Some(s) if confirmed || percent >= MIN_PERCENT => Ok((percent, s)),
            _ => Err(format!(
                "not mainly {name} ({name} is {percent}% of the code; it must be at least {MIN_PERCENT}% and the largest or second largest language{})",
                match larger.as_slice() {
                    [] => String::new(),
                    l => format!(
                        "; larger: {}",
                        l.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", ")
                    ),
                }
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OTHER_STORE: &str = r#"
id = "other-store"
name = "Other Store"
site = "https://store.example.org"
repository = "https://github.com/example/store"

[language]
name = "Rattle"
github = ["Rust"]
extensions = ["rt"]
confirmed_in = "rattle.toml"
"#;

    fn langs(l: &[(&str, u64)]) -> BTreeMap<String, u64> {
        l.iter().map(|(n, b)| (n.to_string(), *b)).collect()
    }

    fn registry(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rustyard-store-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (file, text) in files {
            std::fs::write(dir.join(file), text).unwrap();
        }
        dir
    }

    fn rattle() -> Language {
        let dir = registry(
            "rattle",
            &[(FILE, OTHER_STORE), ("rattle.toml", "[bob]\n[rattlesql]\n")],
        );
        let store = Store::read(&dir).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert!(!store.is_rustyard());
        store.language
    }

    #[test]
    fn rust_must_be_largest_or_second_largest() {
        let rust = Store::default().language;
        let share = |l: &[(&str, u64)]| rust.share("app", &rust.tally(langs(l), &[]));
        assert_eq!(share(&[("Rust", 90), ("C", 10)]), Ok((90, Share::Main)));
        // OpenIDEA on 17 December 2026: TypeScript 45.7 MB, Rust 35.8 MB.
        assert_eq!(
            share(&[("TypeScript", 45_686_542), ("Rust", 35_759_825), ("CSS", 1_294_385)]),
            Ok((43, Share::Partial))
        );
        let third = share(&[("Go", 40), ("TypeScript", 31), ("Rust", 30)]).unwrap_err();
        assert!(third.starts_with("not mainly Rust (Rust is 29% of the code"), "{third}");
        assert!(third.contains("larger: Go, TypeScript"), "{third}");
        assert!(share(&[("TypeScript", 75), ("Rust", 25)]).is_err());
        assert!(
            share(&[
                ("Rust", 20),
                ("C", 10),
                ("Go", 10),
                ("Zig", 10),
                ("Lua", 10),
                ("Nix", 10)
            ])
            .is_err()
        );
        assert!(share(&[("C", 10)]).is_err());
        assert!(share(&[]).is_err());
    }

    #[test]
    fn a_registry_without_a_store_file_is_rustyards() {
        let dir = registry("none", &[]);
        let store = Store::read(&dir).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(store, Store::default());
        assert!(store.is_rustyard());
        assert!(!store.language.unconfirmed("anything"));
    }

    #[test]
    fn files_github_does_not_count_are_added_to_the_language() {
        let rattle = rattle();
        let files = [("src/main.rt".into(), 60), ("a.rtf".into(), 500), ("rt".into(), 500)];
        let tally = rattle.tally(langs(&[("Rust", 20), ("Python", 20)]), &files);
        assert_eq!(tally, langs(&[("Rattle", 80), ("Python", 20)]));
        assert_eq!(rattle.share("bob", &tally), Ok((80, Share::Main)));
        let counted_by_github = rattle.tally(langs(&[("Rattle", 60), ("Rust", 20)]), &files);
        assert_eq!(counted_by_github, langs(&[("Rattle", 80)]));
    }

    #[test]
    fn a_language_statistics_cannot_tell_apart_needs_a_maintainer() {
        let rattle = rattle();
        let rust_app = rattle.tally(langs(&[("Rust", 100)]), &[]);
        assert_eq!(
            rattle.share("ripgrep", &rust_app).unwrap_err(),
            "not confirmed as written in Rattle: add it to rattle.toml"
        );
        let mostly_tests = langs(&[("Python", 60), ("C", 25), ("Rattle", 15)]);
        assert_eq!(rattle.share("rattlesql", &mostly_tests), Ok((15, Share::Partial)));
        assert!(rattle.share("bob", &langs(&[("Python", 60)])).is_err());
    }

    #[test]
    fn a_store_file_with_a_mistake_is_refused() {
        for (from, to, why) in [
            ("https://store.example.org", "http://store.example.org", "`site`"),
            ("example/store", "example/store/", "`repository`"),
            ("id = \"other-store\"", "id = \"Other Store\"", "invalid id"),
            ("extensions", "extension", "unknown field"),
            ("rattle.toml", "missing.toml", "missing.toml"),
        ] {
            let dir = registry("mistake", &[(FILE, &OTHER_STORE.replace(from, to))]);
            let error = Store::read(&dir).unwrap_err().to_string();
            std::fs::remove_dir_all(dir).unwrap();
            assert!(error.contains(why), "{error}");
        }
    }
}
