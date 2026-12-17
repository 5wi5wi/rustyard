//! User settings, stored as a small TOML file.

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
    /// The user has answered whether Rustyard should be in the Start menu.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub start_menu_answered: bool,
}

/// A manager this version does not know means a direct download, not that the
/// other settings are lost.
fn known_manager<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Manager>, D::Error> {
    Ok(Manager::from_key(&String::deserialize(d)?))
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
        // Nothing new is written until the user chooses a manager.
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
}
