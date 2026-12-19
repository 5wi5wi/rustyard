//! Installation receipts: one small TOML file per managed application,
//! recording what was installed, how, and exactly which files Rustyard
//! created. Uninstall removes those files and nothing else.

use crate::assets::Format;
use crate::paths::Paths;
use crate::pkgmgr::Manager;
use crate::{Result, bail, io_at};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    pub id: String,
    pub name: String,
    pub version: String,
    pub method: Method,
    /// Download URL, or `<manager>:<package>`.
    pub source: String,
    pub verification: Verification,
    /// Seconds since the Unix epoch.
    pub installed_at: u64,
    /// Files and directories Rustyard created and owns.
    #[serde(default)]
    pub files: Vec<PathBuf>,
    /// Program links/copies placed in the bin directory.
    #[serde(default)]
    pub executables: Vec<PathBuf>,
    /// What "Open" starts.
    #[serde(default)]
    pub launch: Option<PathBuf>,
    #[serde(default)]
    pub gui: bool,
    /// Old command names this app has taken over.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replaces: Vec<crate::replace::Takeover>,
    /// SHA-256 of each copied program in the bin directory, by file name, as
    /// Rustyard left it. Links need none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub copies: BTreeMap<String, String>,
    /// SHA-256 of the download, lowercase hex, so a pulled file can be
    /// recognised later. None for package-manager installs and older receipts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Method {
    /// Rustyard placed the files itself and can update and remove them.
    Managed { format: Format },
    /// The OS installer did the work; Rustyard only kept the verified download.
    Assisted { format: Format },
    /// Delegated to a package manager.
    Package { manager: Manager, package: String },
}

impl Method {
    pub fn label(&self) -> String {
        match self {
            Method::Managed { format } => format!("Managed by Rustyard ({})", format.label()),
            Method::Assisted { format } => format!("Installed with the system installer ({})", format.label()),
            Method::Package { manager, package } => format!("{} package `{package}`", manager.label()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verification {
    PublisherChecksum,
    RegistryPin,
    GithubDigest,
    PackageManager,
    Unverified,
}

impl Verification {
    pub fn is_verified(self) -> bool {
        !matches!(self, Verification::Unverified)
    }

    pub fn label(self) -> &'static str {
        match self {
            Verification::PublisherChecksum => "Verified: publisher checksum",
            Verification::RegistryPin => "Verified: registry checksum",
            Verification::GithubDigest => "Verified: GitHub upload digest",
            Verification::PackageManager => "Left to the package manager",
            Verification::Unverified => "Unverified: no checksum published",
        }
    }

    pub fn explain(self) -> &'static str {
        match self {
            Verification::PublisherChecksum => {
                "The download matched the SHA-256 checksum the project published with the release."
            }
            Verification::RegistryPin => {
                "The download matched the SHA-256 checksum recorded in the reviewed registry manifest."
            }
            Verification::GithubDigest => {
                "The download matched the SHA-256 digest GitHub computed when the file was uploaded to the release. \
                 This proves the file was not altered in transit; it does not prove who built it."
            }
            Verification::PackageManager => {
                "The package manager does the download and any checks, not Rustyard. It may have an older version than the project."
            }
            Verification::Unverified => {
                "The project published no checksum, so Rustyard could not confirm the file's integrity beyond HTTPS."
            }
        }
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Write via a temporary file and rename, so readers never see half a file.
/// The temporary file is flushed to disk first, so a power cut does not
/// leave an empty file in its place. Errors name `path`: nobody knows the other.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(io_at("create", parent))?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let mut f = std::fs::File::create(&tmp).map_err(io_at("write", path))?;
    let flushed = f.write_all(bytes).and_then(|()| f.sync_all());
    drop(f);
    flushed
        .map_err(io_at("write", path))
        .and_then(|()| std::fs::rename(&tmp, path).map_err(io_at("write", path)))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
}

fn file(paths: &Paths, id: &str) -> Result<PathBuf> {
    if !crate::manifest::is_valid_id(id) {
        bail!("invalid application id `{id}`");
    }
    Ok(paths.receipts.join(format!("{id}.toml")))
}

pub fn load(paths: &Paths, id: &str) -> Option<Receipt> {
    let text = std::fs::read_to_string(file(paths, id).ok()?).ok()?;
    // A receipt stored under another app's name is not this app's.
    toml::from_str::<Receipt>(&text).ok().filter(|r| r.id == id)
}

pub fn load_all(paths: &Paths) -> Vec<Receipt> {
    let Ok(dir) = std::fs::read_dir(&paths.receipts) else {
        return Vec::new();
    };
    let mut v: Vec<Receipt> = dir
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "toml"))
        .filter_map(|e| toml::from_str(&std::fs::read_to_string(e.path()).ok()?).ok())
        .collect();
    v.sort_by_key(|a| a.name.to_lowercase());
    v
}

/// The receipt files `load_all` skips because they cannot be read or do not
/// parse, sorted. A missing folder has none; one that cannot be listed is
/// itself what does not read.
pub fn unreadable(paths: &Paths) -> Vec<PathBuf> {
    let dir = match std::fs::read_dir(&paths.receipts) {
        Ok(dir) => dir,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(_) => return vec![paths.receipts.clone()],
    };
    let mut v: Vec<PathBuf> = dir
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .filter(|p| {
            std::fs::read_to_string(p)
                .ok()
                .and_then(|t| toml::from_str::<Receipt>(&t).ok())
                .is_none()
        })
        .collect();
    v.sort();
    v
}

/// Returns where a receipt already there that did not read was kept: it may
/// hold names the app took over, so it is never written over unkept.
pub fn save(paths: &Paths, r: &Receipt) -> Result<Option<PathBuf>> {
    let file = file(paths, &r.id)?;
    let kept = keep_unreadable(&file)?;
    write_atomic(&file, toml::to_string_pretty(r)?.as_bytes())?;
    Ok(kept)
}

fn keep_unreadable(file: &Path) -> Result<Option<PathBuf>> {
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_at("read", file)(e)),
    };
    let reads = std::str::from_utf8(&bytes)
        .ok()
        .is_some_and(|t| toml::from_str::<Receipt>(t).is_ok());
    if reads {
        return Ok(None);
    }
    crate::config::keep(file, &bytes)
        .map(Some)
        .map_err(|(bad, e)| io_at("keep a copy at", &bad)(e))
}

pub fn delete(paths: &Paths, id: &str) -> Result<()> {
    let f = file(paths, id)?;
    if f.exists() {
        std::fs::remove_file(f)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let dir = crate::archive::tests::temp_dir("receipt");
        let paths = Paths::under(dir.clone());
        let r = Receipt {
            id: "ripgrep".into(),
            name: "ripgrep".into(),
            version: "14.1.1".into(),
            method: Method::Managed { format: Format::Zip },
            source: "https://example.com/rg.zip".into(),
            verification: Verification::PublisherChecksum,
            installed_at: 1,
            files: vec![paths.apps.join("ripgrep")],
            executables: vec![paths.bin.join("rg")],
            launch: Some(paths.bin.join("rg")),
            gui: false,
            replaces: vec![crate::replace::Takeover {
                command: "grep".into(),
                mode: crate::replace::Mode::Retire,
                program: "rg".into(),
            }],
            copies: [("rg.exe".to_string(), "ab".to_string())].into(),
            sha256: Some("cd".repeat(32)),
        };
        save(&paths, &r).unwrap();
        assert_eq!(load(&paths, "ripgrep").unwrap(), r);
        assert_eq!(load_all(&paths), vec![r.clone()]);
        let pkg = Receipt {
            id: "zed".into(),
            method: Method::Package {
                manager: Manager::Homebrew,
                package: "zed".into(),
            },
            ..r.clone()
        };
        save(&paths, &pkg).unwrap();
        assert_eq!(load(&paths, "zed").unwrap(), pkg);
        delete(&paths, "zed").unwrap();
        assert!(load(&paths, "zed").is_none());
        assert!(load(&paths, "../evil").is_none());
        // Receipts written before `sha256` existed still load.
        let old = toml::to_string(&Receipt { sha256: None, ..r }).unwrap();
        assert!(!old.contains("sha256"));
        std::fs::write(paths.receipts.join("ripgrep.toml"), &old).unwrap();
        assert_eq!(load(&paths, "ripgrep").map(|r| r.sha256), Some(None));
        // A receipt filed under another app's name is not that app's.
        std::fs::write(paths.receipts.join("mismatch.toml"), old).unwrap();
        assert!(load(&paths, "mismatch").is_none());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn an_unreadable_receipt_is_kept_before_it_is_written_over() {
        let dir = crate::archive::tests::temp_dir("receipt-torn");
        let paths = Paths::under(dir.clone());
        let r = Receipt {
            id: "eza".into(),
            name: "eza".into(),
            version: "1.0.0".into(),
            method: Method::Managed { format: Format::Zip },
            source: "https://example.com/eza.zip".into(),
            verification: Verification::PublisherChecksum,
            installed_at: 1,
            files: Vec::new(),
            executables: Vec::new(),
            launch: None,
            gui: false,
            replaces: Vec::new(),
            copies: Default::default(),
            sha256: None,
        };
        std::fs::create_dir_all(&paths.receipts).unwrap();
        let torn = paths.receipts.join("eza.toml");
        std::fs::write(&torn, "").unwrap();

        let kept = save(&paths, &r).unwrap().expect("the empty receipt must be kept");
        assert_eq!(kept, paths.receipts.join("eza.toml.bad"));
        assert_eq!(std::fs::read(&kept).unwrap(), b"");
        assert_eq!(load(&paths, "eza").unwrap(), r);

        std::fs::write(&torn, "id = [not toml").unwrap();
        let kept = save(&paths, &r).unwrap().expect("the broken receipt must be kept");
        assert_eq!(kept, paths.receipts.join("eza.toml.bad2"));
        assert_eq!(std::fs::read(&kept).unwrap(), b"id = [not toml");
        assert_eq!(std::fs::read(paths.receipts.join("eza.toml.bad")).unwrap(), b"");

        assert_eq!(save(&paths, &r).unwrap(), None, "a receipt that reads is not kept");
        assert!(unreadable(&paths).is_empty(), "the kept copies are not receipts");
        std::fs::remove_dir_all(dir).ok();
    }
}
