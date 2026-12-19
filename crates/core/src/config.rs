use crate::paths::Paths;
use crate::pkgmgr::Manager;
use crate::{Result, bail, registry};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: ThemeChoice,
    /// Where the compact registry index is downloaded from.
    #[serde(deserialize_with = "current_registry_url")]
    pub registry_url: String,
    /// Allow installing through package managers already on this machine
    /// (Homebrew, WinGet, Scoop, Flatpak, Cargo, ...) when no direct
    /// download fits. Rustyard never installs a package manager itself.
    pub use_package_managers: bool,
    /// Install through this package manager when it has the application.
    /// `None`: direct downloads first. Applications that are already
    /// installed stay with whatever installed them.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "known_manager")]
    pub install_with: Option<Manager>,
    /// Applications (by id) updated without asking, when the update is a
    /// verified portable download that needs no administrator rights.
    /// Off for every application unless the user turns it on.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub auto_update: BTreeSet<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub start_menu_answered: bool,
    /// Asked once, after the first app Rustyard installs, to star Rustyard.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub star_asked: bool,
    /// The Oxidize walkthrough was finished or skipped, so it does not open
    /// on its own again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub oxidize_seen: bool,
    /// Set when config.toml holds settings that were neither loaded nor kept.
    /// Only `load_noting` can set it; visible so `..Config::default()` works.
    #[doc(hidden)]
    #[serde(skip)]
    pub unsaved: Unsaved,
}

/// Why `save` must not replace config.toml, if it must not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unsaved(Option<Why>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    NotOpened,
    /// It did not parse, and copying it aside failed.
    NotKept,
}

/// A manager this version does not know means a direct download, not that the
/// other settings are lost.
fn known_manager<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Manager>, D::Error> {
    Ok(Manager::from_key(&String::deserialize(d)?))
}

/// Saving any setting wrote the default URL too, so a saved old default is
/// not a choice the user made: it moves with the default. Other URLs stay.
fn current_registry_url<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    let url = String::deserialize(d)?;
    Ok(if url == registry::LEGACY_URL {
        registry::DEFAULT_URL.to_string()
    } else {
        url
    })
}

/// Copies `bytes` beside `file`, a .toml file, as <name>.toml.bad, or .bad2,
/// .bad3 and so on when that name holds something else: a kept file is never
/// replaced. Returns the file that holds them, or the one that could not be used.
pub(crate) fn keep(file: &Path, bytes: &[u8]) -> std::result::Result<PathBuf, (PathBuf, std::io::Error)> {
    use std::io::Write;
    let mut n = 1;
    loop {
        let bad = file.with_extension(if n == 1 {
            "toml.bad".to_string()
        } else {
            format!("toml.bad{n}")
        });
        // `create_new` cannot overwrite a file that appeared meanwhile.
        match std::fs::File::create_new(&bad) {
            Ok(mut f) => {
                let written = f.write_all(bytes).and_then(|()| f.sync_all());
                drop(f);
                if let Err(e) = written {
                    // Half a copy would only take up the name.
                    let _ = std::fs::remove_file(&bad);
                    return Err((bad, e));
                }
                return Ok(bad);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => match std::fs::read(&bad) {
                Ok(kept) if kept == bytes => return Ok(bad),
                Ok(_) => n += 1,
                Err(e) => return Err((bad, e)),
            },
            Err(e) => return Err((bad, e)),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            theme: ThemeChoice::System,
            registry_url: registry::DEFAULT_URL.to_string(),
            use_package_managers: true,
            install_with: None,
            auto_update: BTreeSet::new(),
            start_menu_answered: false,
            star_asked: false,
            oxidize_seen: false,
            unsaved: Unsaved(None),
        }
    }
}

impl Config {
    pub fn load(paths: &Paths) -> Config {
        Config::load_noting(paths).0
    }

    /// Like `load`, plus what to tell the user when config.toml did not read.
    pub fn load_noting(paths: &Paths) -> (Config, Option<String>) {
        let bytes = match std::fs::read(&paths.config_file) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Config::default(), None),
            Err(e) => {
                let note = format!(
                    "Your settings in {} could not be opened ({e}), so Rustyard is using default settings. \
                     Changes to settings will not be saved. Restart Rustyard once the file can be opened.",
                    paths.config_file.display()
                );
                return (Config::unsaved(Why::NotOpened), Some(note));
            }
        };
        let parsed = std::str::from_utf8(&bytes).ok().and_then(|t| toml::from_str(t).ok());
        if let Some(config) = parsed {
            return (config, None);
        }
        // Keep what the user wrote, so the next save cannot lose it.
        // Defaults still load if this copy fails, but are never saved.
        match keep(&paths.config_file, &bytes) {
            Ok(bad) => {
                let note = format!(
                    "Your settings in {} could not be read, so Rustyard started with default settings. \
                     Your file was kept as {}.",
                    paths.config_file.display(),
                    bad.display()
                );
                (Config::default(), Some(note))
            }
            Err((bad, e)) => {
                let note = format!(
                    "Your settings in {} could not be read, so Rustyard is using default settings. \
                     Changes to settings will not be saved, because your file could not be copied to {} ({e}). \
                     Correct or delete the file, then restart Rustyard.",
                    paths.config_file.display(),
                    bad.display()
                );
                (Config::unsaved(Why::NotKept), Some(note))
            }
        }
    }

    fn unsaved(why: Why) -> Config {
        Config {
            unsaved: Unsaved(Some(why)),
            ..Config::default()
        }
    }

    /// Refused when the user's own settings never loaded: saving would
    /// replace them with defaults.
    pub fn save(&self, paths: &Paths) -> Result<()> {
        let file = paths.config_file.display();
        match self.unsaved.0 {
            Some(Why::NotOpened) => bail!(
                "nothing was saved, because {file} could not be opened when Rustyard started and saving would \
                 replace your settings in it. Restart Rustyard once the file can be opened."
            ),
            Some(Why::NotKept) => bail!(
                "nothing was saved, because {file} could not be read or copied when Rustyard started and saving \
                 would replace what you wrote in it. Correct or delete the file, then restart Rustyard."
            ),
            None => {}
        }
        crate::receipts::write_atomic(&paths.config_file, toml::to_string_pretty(self)?.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_from_other_versions_are_read() {
        // 0.3.4 and older, which know nothing of `install_with`.
        let old = "theme = \"dark\"\nuse_package_managers = false\n";
        let c: Config = toml::from_str(old).unwrap();
        assert_eq!((c.install_with, c.use_package_managers), (None, false));
        assert!(!toml::to_string(&c).unwrap().contains("install_with"));

        let chosen = Config {
            install_with: Some(Manager::Winget),
            ..c
        };
        let text = toml::to_string(&chosen).unwrap();
        assert!(text.contains("install_with = \"winget\""));
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), chosen);

        // A manager from a newer version must not reset the rest.
        let c: Config = toml::from_str("theme = \"dark\"\ninstall_with = \"someday\"\n").unwrap();
        assert_eq!((c.install_with, c.theme), (None, ThemeChoice::Dark));
    }

    #[test]
    fn a_saved_old_default_registry_url_follows_the_default() {
        let read = |url: &str| toml::from_str::<Config>(&format!("registry_url = \"{url}\"\n")).unwrap();
        assert_eq!(read(registry::LEGACY_URL).registry_url, registry::DEFAULT_URL);
        assert_eq!(read(registry::DEFAULT_URL).registry_url, registry::DEFAULT_URL);
        let own = "https://example.com/mirror/index.json";
        assert_eq!(read(own).registry_url, own);
        assert_eq!(Config::default().registry_url, registry::DEFAULT_URL);
    }
}

#[cfg(test)]
mod bad_file_tests;
