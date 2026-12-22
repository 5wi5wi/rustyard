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
    Package {
        manager: Manager,
        package: String,
        /// None in receipts from before Rustyard recorded this.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        installed_by: Option<InstalledBy>,
    },
}

/// Who had the package manager install an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstalledBy {
    Rustyard,
    /// It was there before Rustyard managed it.
    User,
}

impl Receipt {
    /// Why this app may be the user's own, so that only the user removes it:
    /// a package manager has it, and Rustyard is not known to have installed it.
    pub fn may_be_the_users(&self) -> Option<String> {
        let Method::Package {
            manager, installed_by, ..
        } = &self.method
        else {
            return None;
        };
        let (name, label) = (&self.name, manager.label());
        match installed_by {
            Some(InstalledBy::Rustyard) => None,
            Some(InstalledBy::User) => Some(format!("{name} was installed with {label} before Rustyard managed it")),
            None => Some(format!("Rustyard has no record of who installed {name} with {label}")),
        }
    }
}

impl Method {
    pub fn label(&self) -> String {
        match self {
            Method::Managed { format } => format!("Managed by Rustyard ({})", format.label()),
            Method::Assisted { format } => format!("Installed with the system installer ({})", format.label()),
            Method::Package { manager, package, .. } => format!("{} package `{package}`", manager.label()),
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
    let path = file(paths, id).ok()?;
    parse(&path, &std::fs::read(&path).ok()?)
}

fn decode(bytes: &[u8]) -> Option<Receipt> {
    let receipt: Receipt = toml::from_str(std::str::from_utf8(bytes).ok()?).ok()?;
    crate::manifest::is_valid_id(&receipt.id).then_some(receipt)
}

fn parse(path: &Path, bytes: &[u8]) -> Option<Receipt> {
    let id = path.file_stem()?.to_str()?;
    let receipt = decode(bytes)?;
    (receipt.id == id || (cfg!(windows) && receipt.id.eq_ignore_ascii_case(id))).then_some(receipt)
}

/// Only suggest a filename from a complete receipt with a valid application ID.
pub fn misfiled_hint(path: &Path) -> Option<String> {
    let receipt = decode(&std::fs::read(path).ok()?)?;
    let expected = format!("{}.toml", receipt.id);
    if path.with_file_name(&expected).try_exists().unwrap_or(true) {
        Some(format!(
            "expected {expected}; do not overwrite it. Check which file to keep and move the extra copy outside the receipts folder"
        ))
    } else {
        Some(format!("rename to {expected} if this is the original receipt"))
    }
}

/// Read valid receipts and report unreadable, malformed or misfiled ones in
/// one pass. A missing folder is empty. A listing error names the folder.
pub fn scan(paths: &Paths) -> (Vec<Receipt>, Vec<PathBuf>) {
    let dir = match std::fs::read_dir(&paths.receipts) {
        Ok(dir) => dir,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Vec::new(), Vec::new()),
        Err(_) => return (Vec::new(), vec![paths.receipts.clone()]),
    };
    let (mut valid, mut bad) = (Vec::new(), Vec::new());
    for entry in dir {
        let Ok(entry) = entry else {
            bad.push(paths.receipts.clone());
            continue;
        };
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|x| x == "toml" || (cfg!(windows) && x.eq_ignore_ascii_case("toml")))
        {
            match std::fs::read(&path).ok().and_then(|bytes| parse(&path, &bytes)) {
                Some(r) => valid.push(r),
                None => bad.push(path),
            }
        }
    }
    valid.sort_by_cached_key(|r| r.name.to_lowercase());
    bad.sort();
    bad.dedup();
    (valid, bad)
}

pub fn load_all(paths: &Paths) -> Vec<Receipt> {
    scan(paths).0
}

pub fn unreadable(paths: &Paths) -> Vec<PathBuf> {
    scan(paths).1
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
    if parse(file, &bytes).is_some() {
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
                installed_by: Some(InstalledBy::User),
            },
            ..r.clone()
        };
        save(&paths, &pkg).unwrap();
        assert_eq!(load(&paths, "zed").unwrap(), pkg);
        // Package receipts written before `installed_by` existed still load.
        let text = toml::to_string(&pkg).unwrap();
        let before = text.replace("installed_by = \"user\"\n", "");
        assert_ne!(before, text);
        std::fs::write(paths.receipts.join("zed.toml"), before).unwrap();
        assert!(matches!(
            load(&paths, "zed").unwrap().method,
            Method::Package { installed_by: None, .. }
        ));
        delete(&paths, "zed").unwrap();
        assert!(load(&paths, "zed").is_none());
        assert!(load(&paths, "../evil").is_none());
        // Receipts written before `sha256` existed still load.
        let old = toml::to_string(&Receipt { sha256: None, ..r }).unwrap();
        assert!(!old.contains("sha256"));
        std::fs::write(paths.receipts.join("ripgrep.toml"), &old).unwrap();
        assert_eq!(load(&paths, "ripgrep").map(|r| r.sha256), Some(None));
        // A receipt filed under another app's name is not that app's.
        let mismatch = paths.receipts.join("zed.toml");
        std::fs::write(&mismatch, &old).unwrap();
        assert!(load(&paths, "zed").is_none());
        assert_eq!(load_all(&paths), vec![load(&paths, "ripgrep").unwrap()]);
        assert_eq!(unreadable(&paths), vec![mismatch]);
        let kept = save(&paths, &pkg).unwrap().expect("keep the misfiled receipt");
        assert_eq!(std::fs::read_to_string(kept).unwrap(), old);
        assert_eq!(load(&paths, "zed").unwrap(), pkg);
        assert!(unreadable(&paths).is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn only_what_rustyard_installed_is_surely_not_the_users() {
        let r = |method| Receipt {
            id: "eza".into(),
            name: "eza".into(),
            version: "1.0.0".into(),
            method,
            source: String::new(),
            verification: Verification::PackageManager,
            installed_at: 1,
            files: Vec::new(),
            executables: Vec::new(),
            launch: None,
            gui: false,
            replaces: Vec::new(),
            copies: Default::default(),
            sha256: None,
        };
        let brew = |installed_by| {
            r(Method::Package {
                manager: Manager::Homebrew,
                package: "eza".into(),
                installed_by,
            })
            .may_be_the_users()
        };
        assert_eq!(brew(Some(InstalledBy::Rustyard)), None);
        assert!(
            brew(Some(InstalledBy::User))
                .unwrap()
                .contains("before Rustyard managed it")
        );
        assert!(brew(None).unwrap().contains("no record"));
        assert_eq!(r(Method::Managed { format: Format::Zip }).may_be_the_users(), None);
        assert_eq!(r(Method::Assisted { format: Format::Msi }).may_be_the_users(), None);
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
