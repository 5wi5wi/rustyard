//! Where Rustyard keeps things. Everything lives in per-user directories;
//! Rustyard never needs administrator rights for the files it manages.
//!
//! | what        | Windows                       | macOS                                  | Linux                  |
//! |-------------|-------------------------------|----------------------------------------|------------------------|
//! | data        | `%LOCALAPPDATA%\rustyard`     | `~/Library/Application Support/rustyard` | `~/.local/share/rustyard` |
//! | executables | `<data>\bin`                  | `~/.local/bin`                         | `~/.local/bin`         |
//! | app bundles | –                             | `~/Applications`                       | –                      |
//! | launchers   | `Rustyard Apps` in the Start menu | –                                  | `~/.local/share/applications` |
//! | Rustyard itself (`self install`) | `%LOCALAPPDATA%\Programs\Rustyard` | – | – |
//!
//! Setting `RUSTYARD_HOME` puts everything under one directory (portable
//! mode, and what the tests use).

use crate::Result;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Paths {
    pub data: PathBuf,
    pub cache: PathBuf,
    pub config_file: PathBuf,
    pub bin: PathBuf,
    pub apps: PathBuf,
    pub receipts: PathBuf,
    pub staging: PathBuf,
    pub downloads: PathBuf,
    pub mac_apps: PathBuf,
    /// Launcher entries: Linux `.desktop` files, Windows Start menu shortcuts.
    pub desktop_entries: PathBuf,
    /// Where `rustyard self install` puts Rustyard itself.
    pub own_home: PathBuf,
    /// Set by `RUSTYARD_HOME`: the user's real shell profiles are left alone.
    pub isolated: bool,
}

impl Paths {
    pub fn detect() -> Result<Paths> {
        if let Some(home) = std::env::var_os("RUSTYARD_HOME").filter(|v| !v.is_empty()) {
            return Ok(Paths {
                isolated: true,
                ..Paths::under(PathBuf::from(home))
            });
        }
        let home = dirs::home_dir().ok_or_else(|| crate::Error::new("cannot find the home directory"))?;
        let local = dirs::data_local_dir().unwrap_or_else(|| home.join(".local/share"));
        let own_home = local.join("Programs").join("Rustyard");
        let data = local.join("rustyard");
        let cache = dirs::cache_dir().unwrap_or_else(|| data.join("cache")).join("rustyard");
        let config_dir = dirs::config_dir().unwrap_or_else(|| data.clone()).join("rustyard");
        let bin = if cfg!(windows) {
            data.join("bin")
        } else {
            home.join(".local").join("bin")
        };
        Ok(Paths {
            config_file: config_dir.join("config.toml"),
            apps: data.join("apps"),
            receipts: data.join("receipts"),
            staging: data.join("staging"),
            downloads: data.join("downloads"),
            mac_apps: home.join("Applications"),
            desktop_entries: if cfg!(windows) {
                dirs::config_dir()
                    .unwrap_or_else(|| data.clone())
                    .join(r"Microsoft\Windows\Start Menu\Programs\Rustyard Apps")
            } else {
                dirs::data_dir()
                    .unwrap_or_else(|| home.join(".local/share"))
                    .join("applications")
            },
            bin,
            data,
            cache,
            own_home,
            isolated: false,
        })
    }

    pub fn under(root: PathBuf) -> Paths {
        Paths {
            cache: root.join("cache"),
            config_file: root.join("config.toml"),
            bin: root.join("bin"),
            apps: root.join("apps"),
            receipts: root.join("receipts"),
            staging: root.join("staging"),
            downloads: root.join("downloads"),
            mac_apps: root.join("Applications"),
            desktop_entries: root.join("applications"),
            own_home: root.join("Programs").join("Rustyard"),
            data: root,
            isolated: false,
        }
    }

    /// Roots inside which Rustyard may create and delete files. A receipt
    /// path outside these roots is never deleted, whatever the receipt says.
    pub fn managed_roots(&self) -> [&Path; 5] {
        [
            &self.bin,
            &self.apps,
            &self.mac_apps,
            &self.desktop_entries,
            &self.downloads,
        ]
    }

    pub fn is_managed(&self, path: &Path) -> bool {
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return false;
        }
        self.managed_roots()
            .iter()
            .any(|root| path.starts_with(root) && path != *root)
    }

    /// A folder between the managed root and `path` is a symbolic link, so
    /// the path text says "inside" while the file is somewhere else. The
    /// roots (`~/.local/bin`, `~/Applications`) are shared with other
    /// programs, so Rustyard never removes a file reached that way. The root
    /// itself may be a link (dotfiles often make it one).
    pub fn reached_through_link(&self, path: &Path) -> bool {
        let Some(root) = self.managed_roots().into_iter().find(|r| path.starts_with(r)) else {
            return false;
        };
        let mut dir = path.parent();
        while let Some(d) = dir {
            if d == root || !d.starts_with(root) {
                return false;
            }
            if std::fs::symlink_metadata(d).is_ok_and(|m| m.file_type().is_symlink()) {
                return true;
            }
            dir = d.parent();
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_roots() {
        let p = Paths::under(PathBuf::from("/r"));
        assert!(p.is_managed(Path::new("/r/bin/rg")));
        assert!(p.is_managed(Path::new("/r/apps/zed/zed")));
        assert!(!p.is_managed(Path::new("/r/bin")));
        assert!(!p.is_managed(Path::new("/r/bin/../../etc/passwd")));
        assert!(!p.is_managed(Path::new("/usr/bin/grep")));
        assert!(!p.is_managed(Path::new("/r/receipts/x.toml")));
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_inside_a_root_is_not_followed() {
        let dir = std::env::temp_dir().join(format!("rustyard-test-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = Paths::under(dir.join("home"));
        std::fs::create_dir_all(&p.bin).unwrap();
        std::fs::create_dir_all(dir.join("outside")).unwrap();
        std::os::unix::fs::symlink(dir.join("outside"), p.bin.join("linkdir")).unwrap();
        std::fs::create_dir_all(p.apps.join("zed")).unwrap();
        assert!(p.reached_through_link(&p.bin.join("linkdir/victim.txt")));
        assert!(!p.reached_through_link(&p.bin.join("rg")));
        assert!(!p.reached_through_link(&p.apps.join("zed/zed")));
        std::fs::remove_dir_all(dir).ok();
    }
}
