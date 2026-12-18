use crate::paths::Paths;
use crate::pkgmgr::Manager;
use crate::{Result, registry};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeSet;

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
        }
    }
}

impl Config {
    pub fn load(paths: &Paths) -> Config {
        std::fs::read_to_string(&paths.config_file)
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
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
