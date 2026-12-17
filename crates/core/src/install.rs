//! The installation engine: one plan → execute → receipt pipeline behind a
//! single Install / Update / Open / Uninstall interface, whatever the
//! underlying distribution mechanism is.
//!
//! 1. [`plan`] decides *how* to install on this machine, deterministically:
//!    manifest override → best GitHub release asset → an installed package
//!    manager → building from source with Cargo. Nothing is downloaded or
//!    changed yet; the plan is shown to the user for explicit approval.
//! 2. [`execute`] downloads into a private staging directory, verifies the
//!    checksum, extracts safely, swaps the result into place atomically and
//!    writes a receipt listing every file it created.
//! 3. [`uninstall`] removes exactly the files in the receipt, and only if
//!    they are inside Rustyard's own directories.

use crate::archive::{self, Extracted};
use crate::assets::{self, Asset, Filter, Format, Resolution};
use crate::config::Config;
use crate::manifest::{Kind, Source, url_file_name};
use crate::paths::Paths;
use crate::pkgmgr::{Manager, which};
use crate::platform::{Os, Platform};
use crate::receipts::{self, Method, Receipt, Verification};
use crate::registry::{App, Index};
use crate::{Error, Result, bail, github, net, start_menu, version};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What Rustyard knows about the machine it runs on.
#[derive(Debug, Clone)]
pub struct Host {
    pub platform: Platform,
    pub managers: Vec<Manager>,
    pub dpkg: bool,
    pub rpm: bool,
}

impl Host {
    pub fn detect() -> Option<Host> {
        let platform = Platform::current()?;
        let linux = platform.os == Os::Linux;
        let dpkg = linux && which("dpkg").is_some();
        Some(Host {
            platform,
            managers: Manager::detect(platform.os),
            dpkg,
            rpm: linux && !dpkg && which("rpm").is_some(),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub id: String,
    pub name: String,
    pub version: String,
    pub action: Action,
    /// The verification the plan expects to achieve.
    pub verification: Verification,
    /// Things the user should know before approving.
    pub notes: Vec<String>,
    /// The OS will ask for an administrator password.
    pub elevated: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Download {
        url: String,
        file_name: String,
        size: u64,
        format: Format,
        check: Check,
    },
    Package {
        manager: Manager,
        package: String,
    },
}

/// Ways to verify a download, strongest first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Check {
    pub pinned: Option<String>,
    /// URL of a publisher checksum file, and whether it covers a single file.
    pub checksum_file: Option<(String, bool)>,
    /// GitHub's `sha256:<hex>` asset digest.
    pub digest: Option<String>,
}

impl Plan {
    /// One line for confirmation dialogs.
    pub fn summary(&self) -> String {
        match &self.action {
            Action::Download {
                format,
                file_name,
                size,
                url,
                ..
            } => {
                let host = url.split('/').nth(2).unwrap_or(url);
                let mb = if *size > 0 {
                    format!(" ({:.1} MB)", *size as f64 / 1_048_576.0)
                } else {
                    String::new()
                };
                if format.is_managed() {
                    format!("Download {file_name}{mb} from {host} and install it for your user account.")
                } else {
                    format!("Download {file_name}{mb} from {host} and open it in the system installer.")
                }
            }
            Action::Package { manager, package } => format!("Install `{package}` with {}.", manager.label()),
        }
    }

    pub fn method_label(&self) -> String {
        match &self.action {
            Action::Download { format, .. } => format.label().to_string(),
            Action::Package { manager, .. } => manager.label().to_string(),
        }
    }

    /// Rustyard completes the installation by itself.
    pub fn is_automatic(&self) -> bool {
        match &self.action {
            Action::Download { format, .. } => format.is_managed(),
            Action::Package { .. } => true,
        }
    }
}

/// Assets and version of the latest release: from the index, or (only if
/// the index has none) from one GitHub API call.
fn release_data(app: &App) -> Result<(String, Vec<Asset>)> {
    if let (Some(v), false) = (&app.meta.latest_version, app.meta.assets.is_empty()) {
        return Ok((v.clone(), app.meta.assets.clone()));
    }
    let (owner, repo) = app
        .manifest
        .github()
        .ok_or_else(|| Error::new("not a GitHub repository"))?;
    match github::latest_release(owner, repo)? {
        Some(r) => Ok((r.tag_name.clone(), r.assets())),
        None => Ok((String::new(), Vec::new())),
    }
}

pub(crate) fn download_action(
    assets: &[Asset],
    asset: &Asset,
    format: Format,
    notes: &mut Vec<String>,
) -> (Action, Verification) {
    let mut check = Check::default();
    if let Some(c) = assets::checksum_candidates(assets, &asset.name).first() {
        let single = c.name.to_lowercase().starts_with(&asset.name.to_lowercase());
        check.checksum_file = Some((c.url.clone(), single));
    }
    check.digest = asset.digest.clone().filter(|d| d.starts_with("sha256:"));
    if let Some(sig) = assets::signature_for(assets, &asset.name) {
        notes.push(format!(
            "The project also publishes a signature ({}); Rustyard verifies checksums, not signatures.",
            sig.name
        ));
    }
    let verification = if check.checksum_file.is_some() {
        Verification::PublisherChecksum
    } else if check.digest.is_some() {
        Verification::GithubDigest
    } else {
        Verification::Unverified
    };
    let action = Action::Download {
        url: asset.url.clone(),
        file_name: asset.name.clone(),
        size: asset.size,
        format,
        check,
    };
    (action, verification)
}

fn finish(app: &App, version: String, action: Action, verification: Verification, mut notes: Vec<String>) -> Plan {
    let elevated = match &action {
        Action::Package { manager, .. } => manager.needs_pkexec(),
        Action::Download { format, .. } => matches!(format, Format::Pkg | Format::Deb | Format::Rpm),
    };
    if let Action::Download { format, .. } = &action
        && !format.is_managed()
    {
        notes.push(format!(
            "This is a {}. Rustyard verifies and opens it; you finish the installation in the installer, \
                 and uninstall it from your system settings.",
            format.label()
        ));
    }
    if let Action::Package {
        manager: Manager::Cargo,
        ..
    } = &action
    {
        notes.push("No prebuilt download fits this computer, so Cargo will compile it from source. This can take several minutes.".into());
    }
    Plan {
        id: app.manifest.id.clone(),
        name: app.manifest.name.clone(),
        version,
        action,
        verification,
        notes,
        elevated,
    }
}

fn package_plan(app: &App, host: &Host, version: &str) -> Option<Plan> {
    for &m in Manager::preference(host.platform.os) {
        if !host.managers.contains(&m) {
            continue;
        }
        let pkg = app.manifest.packages.get(m.key()).cloned().or_else(|| match m {
            Manager::Cargo | Manager::CargoBinstall => app.meta.crate_name.clone(),
            _ => None,
        });
        if let Some(package) = pkg {
            let action = Action::Package { manager: m, package };
            return Some(finish(
                app,
                version.to_string(),
                action,
                Verification::PackageManager,
                Vec::new(),
            ));
        }
    }
    None
}

/// Decide how to install `app` on this machine. May make one GitHub API
/// call if the index lacks release data; makes no changes.
pub fn plan(app: &App, host: &Host, config: &Config) -> Result<Plan> {
    if app.manifest.kind != Kind::Application {
        let crate_name = app.meta.crate_name.as_deref().unwrap_or(app.id());
        bail!(
            "{} is a {}, not an application. Add it to a Rust project with `cargo add {crate_name}`.",
            app.manifest.name,
            app.manifest.kind.label().to_lowercase()
        );
    }
    let os = host.platform.os;
    let mut notes = Vec::new();

    if let Some(ov) = app.manifest.install.get(&os) {
        match ov.source().map_err(Error::new)? {
            Source::Package(m) => {
                if !host.managers.contains(&m) {
                    bail!(
                        "On {} {} is installed with {}, which is not available on this computer.",
                        os.label(),
                        app.manifest.name,
                        m.label()
                    );
                }
                let package = ov.package.clone().unwrap_or_default();
                let v = app.meta.latest_version.clone().unwrap_or_default();
                return Ok(finish(
                    app,
                    v,
                    Action::Package { manager: m, package },
                    Verification::PackageManager,
                    notes,
                ));
            }
            Source::Url(format) => {
                let url = ov.url.clone().unwrap_or_default();
                let check = Check {
                    pinned: ov.sha256.clone(),
                    ..Check::default()
                };
                let verification = if check.pinned.is_some() {
                    Verification::RegistryPin
                } else {
                    Verification::Unverified
                };
                let action = Action::Download {
                    file_name: url_file_name(&url).to_string(),
                    url,
                    size: 0,
                    format,
                    check,
                };
                let v = app.meta.latest_version.clone().unwrap_or_else(|| "latest".into());
                return Ok(finish(app, v, action, verification, notes));
            }
            Source::Release(format) => {
                let (version, assets) = release_data(app)?;
                let filter = Filter {
                    pattern: ov.asset_pattern.as_deref(),
                    arches: &ov.arches,
                    format,
                    allow_deb: host.dpkg,
                    allow_rpm: host.rpm,
                };
                return match assets::resolve(&assets, host.platform, filter) {
                    Resolution::Selected {
                        asset,
                        format,
                        emulated,
                    } => {
                        if emulated {
                            notes.push(format!(
                                "No native {} build is published; this one runs under emulation.",
                                host.platform
                            ));
                        }
                        let (action, verification) = download_action(&assets, asset, format, &mut notes);
                        Ok(finish(app, version, action, verification, notes))
                    }
                    Resolution::Ambiguous(c) => bail!(
                        "The registry entry for {} matches {} files for {}; it needs a more specific asset_pattern.",
                        app.manifest.name,
                        c.len(),
                        host.platform
                    ),
                    Resolution::NoMatch(why) => bail!("{} cannot be installed here: {why}.", app.manifest.name),
                };
            }
        }
    }

    let (version, assets) = release_data(app)?;
    let filter = Filter {
        allow_deb: host.dpkg,
        allow_rpm: host.rpm,
        ..Filter::default()
    };
    let failure = match assets::resolve(&assets, host.platform, filter) {
        Resolution::Selected {
            asset,
            format,
            emulated,
        } => {
            if emulated {
                notes.push(format!(
                    "No native {} build is published; this one runs under emulation.",
                    host.platform
                ));
            }
            let (action, verification) = download_action(&assets, asset, format, &mut notes);
            return Ok(finish(app, version, action, verification, notes));
        }
        Resolution::Ambiguous(c) => format!(
            "its latest release has {} files that could fit {} and Rustyard will not guess between them",
            c.len(),
            host.platform
        ),
        Resolution::NoMatch(why) => why,
    };
    if config.use_package_managers
        && let Some(p) = package_plan(app, host, &version)
    {
        return Ok(p);
    }
    bail!("{} cannot be installed automatically: {failure}.", app.manifest.name)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Progress {
    Download { done: u64, total: u64 },
    Verify,
    Extract,
    Install,
    Run(String),
}

/// Removes the staging directory however `execute` ends.
pub(crate) struct Cleanup(pub(crate) PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sanitize_file_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._+-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = s.trim_start_matches('.').to_string();
    if s.is_empty() { "download".into() } else { s }
}

pub(crate) fn verify(check: &Check, original_name: &str, actual: &str) -> Result<Verification> {
    let mismatch = || {
        Error::new(format!(
            "{original_name} does not match its published checksum. It may have been corrupted or tampered with, so it was deleted and nothing was installed."
        ))
    };
    if let Some(pin) = &check.pinned {
        return if pin.eq_ignore_ascii_case(actual) {
            Ok(Verification::RegistryPin)
        } else {
            Err(mismatch())
        };
    }
    let mut result = Verification::Unverified;
    if let Some((url, single)) = &check.checksum_file
        && let Some(expected) = net::get_text(url)
            .ok()
            .and_then(|t| assets::parse_checksum(&t, original_name, *single))
    {
        if !expected.eq_ignore_ascii_case(actual) {
            return Err(mismatch());
        }
        result = Verification::PublisherChecksum;
    }
    if let Some(d) = check.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")) {
        if !d.eq_ignore_ascii_case(actual) {
            return Err(mismatch());
        }
        if result == Verification::Unverified {
            result = Verification::GithubDigest;
        }
    }
    Ok(result)
}

/// The user, or the rule for automatic updates, agreed to a download that
/// would be checked. Without the check it is a different agreement.
fn keeps_promise(planned: Verification, actual: Verification, file_name: &str) -> Result<()> {
    if planned.is_verified() && !actual.is_verified() {
        bail!(
            "The published checksum for {file_name} could not be read, so the download was not checked and nothing was installed. Try again later."
        );
    }
    Ok(())
}

/// Run the plan. `interactive` is true when a terminal is attached (CLI).
pub fn execute(
    plan: &Plan,
    app: &App,
    host: &Host,
    paths: &Paths,
    interactive: bool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Receipt> {
    let base = Receipt {
        id: plan.id.clone(),
        name: plan.name.clone(),
        version: plan.version.clone(),
        method: Method::Managed { format: Format::Binary },
        source: String::new(),
        verification: plan.verification,
        installed_at: receipts::now(),
        files: Vec::new(),
        executables: Vec::new(),
        launch: None,
        gui: app.manifest.gui,
        // Updating keeps the names the app has taken over.
        replaces: receipts::load(paths, &plan.id).map(|r| r.replaces).unwrap_or_default(),
    };

    let receipt = match &plan.action {
        Action::Package { manager, package } => {
            let cmd = manager.command(true, package)?;
            progress(Progress::Run(cmd.display()));
            cmd.run(interactive)?;
            Receipt {
                method: Method::Package {
                    manager: *manager,
                    package: package.clone(),
                },
                source: format!("{}:{package}", manager.key()),
                verification: Verification::PackageManager,
                ..base
            }
        }
        Action::Download {
            url,
            file_name,
            format,
            check,
            ..
        } => {
            let stage = paths
                .staging
                .join(format!("{}-{}-{}", plan.id, std::process::id(), receipts::now()));
            fs::create_dir_all(&stage)?;
            let _cleanup = Cleanup(stage.clone());
            let dl = stage.join("dl").join(sanitize_file_name(file_name));
            let sha = net::download(url, &dl, &mut |done, total| {
                progress(Progress::Download { done, total })
            })?;
            progress(Progress::Verify);
            let verification = verify(check, file_name, &sha)?;
            keeps_promise(plan.verification, verification, file_name)?;
            let base = Receipt {
                source: url.clone(),
                verification,
                ..base
            };
            let content = stage.join("content");
            match format {
                f if f.is_archive() => {
                    progress(Progress::Extract);
                    let files = archive::extract(&dl, *f, &content)?;
                    progress(Progress::Install);
                    place(
                        app,
                        host,
                        paths,
                        &content,
                        &files,
                        Receipt {
                            method: Method::Managed { format: *f },
                            ..base
                        },
                    )?
                }
                Format::Binary | Format::AppImage => {
                    let name = if *format == Format::AppImage {
                        format!("{}.AppImage", plan.id)
                    } else {
                        let stem = app.manifest.binaries.first().map(String::as_str).unwrap_or(&plan.id);
                        format!("{stem}{}", host.platform.exe_suffix())
                    };
                    fs::create_dir_all(&content)?;
                    fs::rename(&dl, content.join(&name))?;
                    make_executable(&content.join(&name))?;
                    let files = [Extracted {
                        path: PathBuf::from(name),
                        executable: true,
                    }];
                    let gui = base.gui || *format == Format::AppImage;
                    progress(Progress::Install);
                    place(
                        app,
                        host,
                        paths,
                        &content,
                        &files,
                        Receipt {
                            method: Method::Managed { format: *format },
                            gui,
                            ..base
                        },
                    )?
                }
                Format::Dmg => {
                    progress(Progress::Extract);
                    copy_app_from_dmg(&dl, &stage.join("mnt"), &content)?;
                    progress(Progress::Install);
                    place(
                        app,
                        host,
                        paths,
                        &content,
                        &[],
                        Receipt {
                            method: Method::Managed { format: Format::Dmg },
                            ..base
                        },
                    )?
                }
                Format::Msi | Format::Installer | Format::Pkg | Format::Deb | Format::Rpm => {
                    let dir = paths.downloads.join(&plan.id);
                    let _ = fs::remove_dir_all(&dir);
                    fs::create_dir_all(&dir)?;
                    let dest = dir.join(sanitize_file_name(file_name));
                    move_path(&dl, &dest)?;
                    progress(Progress::Run(format!("Opening {}", format.label())));
                    open_installer(&dest, *format)?;
                    Receipt {
                        method: Method::Assisted { format: *format },
                        files: vec![dir],
                        ..base
                    }
                }
                _ => bail!("unsupported format"),
            }
        }
    };
    let mut receipt = receipt;
    let moved = crate::replace::refresh(&mut receipt, app);
    receipts::save(paths, &receipt)?;
    if moved {
        crate::replace::sync(paths)?;
    }
    Ok(receipt)
}

pub(crate) fn make_executable(_path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(_path, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Rename, falling back to copy + delete across filesystems.
fn move_path(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    copy_recursive(from, to)?;
    remove_path(from)?;
    Ok(())
}

fn copy_recursive(from: &Path, to: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.is_dir() {
        fs::create_dir_all(to)?;
        for e in fs::read_dir(from)? {
            let e = e?;
            copy_recursive(&e.path(), &to.join(e.file_name()))?;
        }
    } else if meta.file_type().is_symlink() {
        #[cfg(unix)]
        std::os::unix::fs::symlink(fs::read_link(from)?, to)?;
    } else {
        fs::copy(from, to)?;
    }
    Ok(())
}

fn remove_path(p: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(p),
        Ok(_) => fs::remove_file(p),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Delete copies an earlier change had to leave because they were running:
/// `prefix` followed by a number of at least `digits` digits, in `dir`.
fn clear_left_behind(dir: Option<&Path>, prefix: &str, digits: usize) {
    for e in dir.and_then(|d| fs::read_dir(d).ok()).into_iter().flatten().flatten() {
        let name = e.file_name();
        let number = name.to_str().and_then(|n| n.strip_prefix(prefix));
        if number.is_some_and(|n| n.len() >= digits && n.chars().all(|c| c.is_ascii_digit())) {
            let _ = remove_path(&e.path());
        }
    }
}

fn aside_prefix(dst: &Path) -> String {
    format!(".{}.old-", dst.file_name().unwrap_or_default().to_string_lossy())
}

/// Whether what is at `link` in the bin directory is still what Rustyard put
/// there for the app in `app_dir`. Someone may have installed their own
/// program under the same name since.
fn still_ours(link: &Path, app_dir: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(link) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return fs::read_link(link).is_ok_and(|to| to.starts_with(app_dir));
    }
    if link.extension().is_some_and(|x| x == "cmd") {
        let start = format!("@echo off\r\n\"{}", app_dir.display());
        return meta.is_file() && fs::read_to_string(link).is_ok_and(|t| t.starts_with(&start));
    }
    let mut stack = vec![app_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                stack.push(e.path());
            } else if Some(e.file_name().as_os_str()) == link.file_name()
                && m.len() == meta.len()
                && net::sha256_file(&e.path()).ok() == net::sha256_file(link).ok()
            {
                return true;
            }
        }
    }
    false
}

/// The paths in a receipt that Rustyard may remove, programs first, and those
/// it must leave alone.
fn own_files(r: &Receipt, paths: &Paths) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let app_dir = paths.apps.join(&r.id);
    r.executables.iter().chain(&r.files).cloned().partition(|p| {
        let replaced = r.executables.contains(p) && fs::symlink_metadata(p).is_ok() && !still_ours(p, &app_dir);
        paths.is_managed(p) && !replaced
    })
}

/// Replace `dst` with `src` so that `dst` is either fully old or fully new.
fn swap_into(src: &Path, dst: &Path) -> Result<()> {
    let prefix = aside_prefix(dst);
    clear_left_behind(dst.parent(), &prefix, 1);
    let aside = dst.with_file_name(format!("{prefix}{}", std::process::id()));
    let had_old = fs::symlink_metadata(dst).is_ok();
    if had_old {
        fs::rename(dst, &aside).map_err(|e| {
            Error::new(format!(
                "cannot replace {} (is it running? close it and try again): {e}",
                dst.display()
            ))
        })?;
    }
    if let Err(e) = move_path(src, dst) {
        if had_old {
            let _ = fs::rename(&aside, dst);
        }
        return Err(e);
    }
    if had_old {
        // A running program on Windows can keep the old copy locked; it is
        // harmless and removed by a later update.
        let _ = remove_path(&aside);
    }
    Ok(())
}

fn depth(p: &Path) -> usize {
    p.components().count()
}

fn is_program(e: &Extracted, os: Os) -> bool {
    let name = e
        .path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name.contains("uninstall") || (os == Os::Macos && e.path.to_string_lossy().contains(".app/")) {
        return false;
    }
    match os {
        Os::Windows => name.ends_with(".exe"),
        _ => {
            e.executable
                && ![
                    ".so", ".dylib", ".sh", ".bash", ".zsh", ".fish", ".ps1", ".py", ".txt", ".md",
                ]
                .iter()
                .any(|x| name.ends_with(x))
                && !name.contains(".so.")
        }
    }
}

fn program_stem(p: &Path) -> String {
    let n = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    n.strip_suffix(".exe")
        .or_else(|| n.strip_suffix(".EXE"))
        .unwrap_or(&n)
        .to_string()
}

/// Programs in an extracted tree that should be exposed, shallowest first.
fn find_executables(app: &App, files: &[Extracted], os: Os) -> Vec<PathBuf> {
    let wanted = &app.manifest.binaries;
    let mut cands: Vec<&Extracted> = files
        .iter()
        .filter(|e| depth(&e.path) <= 4)
        .filter(|e| is_program(e, os) || (!wanted.is_empty() && wanted.contains(&program_stem(&e.path))))
        .collect();
    cands.sort_by_key(|e| (depth(&e.path), e.path.clone()));
    let mut out: Vec<PathBuf> = Vec::new();
    for e in cands {
        let stem = program_stem(&e.path);
        if !wanted.is_empty() && !wanted.contains(&stem) {
            continue;
        }
        if out.iter().any(|p| program_stem(p) == stem) {
            continue;
        }
        out.push(e.path.clone());
    }
    out
}

fn find_app_bundle(dir: &Path) -> Option<PathBuf> {
    let mut stack = vec![(dir.to_path_buf(), 0)];
    while let Some((d, level)) = stack.pop() {
        for e in fs::read_dir(&d).ok()?.flatten() {
            let p = e.path();
            // Disk images carry a link to /Applications; what is in there
            // is not part of the download.
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            if p.extension().is_some_and(|x| x == "app") && is_dir {
                return Some(p);
            }
            if level < 1 && is_dir {
                stack.push((p, level + 1));
            }
        }
    }
    None
}

/// A Windows program that can be copied on its own: next to it are only
/// other programs, documentation and shell completions. Anything else
/// (DLLs, a `runtime` folder, resources) means it must run where it is.
fn is_standalone_exe(exe: &Path) -> bool {
    let Some(Ok(entries)) = exe.parent().map(fs::read_dir) else {
        return false;
    };
    entries.flatten().all(|e| {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_lowercase();
        if p.is_dir() {
            return matches!(
                name.as_str(),
                "doc" | "docs" | "man" | "complete" | "completion" | "completions" | "autocomplete" | "contrib"
            );
        }
        let ext = p
            .extension()
            .map(|x| x.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        matches!(
            ext.as_str(),
            "exe" | "md" | "txt" | "pdf" | "html" | "1" | "bash" | "fish" | "zsh" | "ps1" | "elv"
        ) || [
            "license",
            "licence",
            "copying",
            "readme",
            "unlicense",
            "changelog",
            "authors",
        ]
        .iter()
        .any(|n| name.starts_with(n))
    })
}

/// Move extracted content into its final place and expose its programs.
fn place(
    app: &App,
    host: &Host,
    paths: &Paths,
    content: &Path,
    files: &[Extracted],
    mut r: Receipt,
) -> Result<Receipt> {
    let old = receipts::load(paths, &r.id);
    let owned = |p: &Path| {
        old.as_ref()
            .is_some_and(|o| o.files.iter().chain(&o.executables).any(|f| f == p))
    };
    let os = host.platform.os;
    // Decided now, while the old files are there to compare with.
    let stale: Vec<PathBuf> = old.iter().flat_map(|o| own_files(o, paths).0).collect();

    // macOS application bundles go to ~/Applications, like a drag-install.
    if os == Os::Macos
        && let Some(bundle) = find_app_bundle(content)
    {
        let target = paths.mac_apps.join(bundle.file_name().unwrap_or_default());
        if target.exists() && !owned(&target) {
            bail!(
                "{} already exists and was not installed by Rustyard. Remove it first, or keep using it.",
                target.display()
            );
        }
        fs::create_dir_all(&paths.mac_apps)?;
        swap_into(&bundle, &target)?;
        r.files = vec![target.clone()];
        r.launch = Some(target);
        r.gui = true;
        remove_stale(&stale, &r);
        return Ok(r);
    }

    let exes = find_executables(app, files, os);
    if exes.is_empty() {
        bail!(
            "Rustyard could not find {}'s program in the download, so nothing was installed.",
            app.manifest.name
        );
    }
    let target = paths.apps.join(&r.id);
    if target.exists() && !owned(&target) {
        bail!(
            "{} exists but is not recorded as Rustyard's; remove it and try again.",
            target.display()
        );
    }
    let mut links = Vec::new();
    for exe in &exes {
        let file_name = exe.file_name().unwrap_or_default();
        // Windows: copy standalone programs; give the rest a `.cmd` shim
        // that runs them in place. Unix: always a symlink.
        let link = if os == Os::Windows && !is_standalone_exe(&content.join(exe)) {
            paths.bin.join(format!("{}.cmd", program_stem(exe)))
        } else {
            paths.bin.join(file_name)
        };
        if owned(&link) && fs::symlink_metadata(&link).is_ok() && !still_ours(&link, &target) {
            bail!(
                "{} was changed after Rustyard installed it, so Rustyard will not overwrite it. Move it away and try again.",
                link.display()
            );
        }
        if fs::symlink_metadata(&link).is_ok() && !owned(&link) {
            bail!(
                "{} already exists and was not installed by Rustyard, so Rustyard will not overwrite it.",
                link.display()
            );
        }
        links.push((exe.clone(), link));
    }

    fs::create_dir_all(&paths.apps)?;
    swap_into(content, &target)?;
    fs::create_dir_all(&paths.bin)?;
    for (exe, link) in &links {
        expose(&target.join(exe), link)?;
    }

    r.files = vec![target.clone()];
    r.executables = links.iter().map(|(_, l)| l.clone()).collect();
    let main = app
        .manifest
        .binaries
        .first()
        .and_then(|b| exes.iter().find(|e| &program_stem(e) == b))
        .unwrap_or(&exes[0]);
    r.launch = Some(target.join(main));

    if os == Os::Linux && r.gui {
        let entry = paths.desktop_entries.join(format!("rustyard-{}.desktop", r.id));
        let exec = target
            .join(main)
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        let text = format!(
            "[Desktop Entry]\nType=Application\nName={}\nExec=\"{exec}\"\nTerminal=false\nComment=Installed by Rustyard\n",
            app.manifest.name.replace(['\n', '\r'], " ")
        );
        receipts::write_atomic(&entry, text.as_bytes())?;
        r.files.push(entry);
    }
    if cfg!(windows) && r.gui {
        let entry = start_menu::entry(paths, &app.manifest.name);
        // The app is installed either way; a shortcut someone else made
        // stays theirs, and one Windows refuses to make is no reason to fail.
        if (!entry.exists() || owned(&entry))
            && start_menu::create(&entry, &target.join(main), "Installed by Rustyard").is_ok()
        {
            r.files.push(entry);
        }
    }
    remove_stale(&stale, &r);
    Ok(r)
}

/// Remove files the previous version created that the new one did not.
fn remove_stale(old: &[PathBuf], new: &Receipt) {
    for p in old {
        if !new.files.contains(p) && !new.executables.contains(p) {
            let _ = remove_path(p);
        }
    }
}

fn expose(target: &Path, link: &Path) -> Result<()> {
    if cfg!(windows)
        && let Some(stem) = link.file_stem()
    {
        // Ten digits: the time, as written below. Shorter could be the user's.
        clear_left_behind(link.parent(), &format!("{}.old-", stem.to_string_lossy()), 10);
    }
    if fs::symlink_metadata(link).is_ok() && remove_path(link).is_err() {
        // A running .exe cannot be deleted on Windows, but can be renamed.
        let aside = link.with_extension(format!("old-{}", receipts::now()));
        fs::rename(link, &aside)?;
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link)?;
    #[cfg(not(unix))]
    if link.extension().is_some_and(|x| x == "cmd") {
        let shim = format!("@echo off\r\n\"{}\" %*\r\n", target.display());
        fs::write(link, shim)?;
    } else if fs::hard_link(target, link).is_err() {
        // A hard link costs no space; copy only across volumes.
        fs::copy(target, link)?;
    }
    Ok(())
}

fn copy_app_from_dmg(dmg: &Path, mount: &Path, content: &Path) -> Result<()> {
    fs::create_dir_all(mount)?;
    let status = Command::new("hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"])
        .arg(mount)
        .arg(dmg)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()?;
    if !status.success() {
        bail!("could not open the disk image");
    }
    let result = (|| {
        let bundle = find_app_bundle(mount).ok_or_else(|| Error::new("the disk image contains no application"))?;
        fs::create_dir_all(content)?;
        let dest = content.join(bundle.file_name().unwrap_or_default());
        // `ditto` preserves bundle symlinks, extended attributes and code signatures.
        let ok = Command::new("ditto").arg(&bundle).arg(&dest).status()?.success();
        if !ok {
            bail!("could not copy the application from the disk image");
        }
        Ok(())
    })();
    let _ = Command::new("hdiutil")
        .args(["detach", "-force"])
        .arg(mount)
        .stdout(Stdio::null())
        .status();
    result
}

fn open_installer(file: &Path, format: Format) -> Result<()> {
    let mut cmd = match format {
        Format::Msi => {
            let mut c = Command::new("msiexec");
            c.arg("/i").arg(file);
            c
        }
        Format::Installer => Command::new(file),
        Format::Pkg => {
            let mut c = Command::new("open");
            c.arg(file);
            c
        }
        _ => {
            let mut c = Command::new("xdg-open");
            c.arg(file);
            c
        }
    };
    cmd.stdin(Stdio::null()).spawn()?;
    Ok(())
}

/// Start an installed application. Windowed apps open directly; terminal
/// tools open in a new terminal window showing their version.
pub fn launch(r: &Receipt, app: Option<&App>) -> Result<()> {
    let target = match &r.launch {
        Some(p) => p.clone(),
        None => {
            let names: Vec<String> = app
                .map(|a| a.manifest.binaries.clone())
                .filter(|b| !b.is_empty())
                .unwrap_or_else(|| vec![r.id.clone()]);
            names
                .iter()
                .find_map(|n| which(n))
                .ok_or_else(|| Error::new(format!("Rustyard cannot find how to start {}.", r.name)))?
        }
    };
    let detached = |c: &mut Command| -> Result<()> {
        c.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    };
    if r.gui {
        if target.extension().is_some_and(|x| x == "app") {
            return detached(Command::new("open").arg(&target));
        }
        return detached(&mut Command::new(&target));
    }
    open_in_terminal(&target, detached)
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn open_in_terminal(exe: &Path, detached: impl Fn(&mut Command) -> Result<()>) -> Result<()> {
    let p = exe.to_string_lossy();
    if cfg!(windows) {
        let mut c = Command::new("cmd");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.raw_arg(format!("/C start \"Rustyard\" cmd /K \"\"{p}\" --version\""));
        }
        return detached(&mut c);
    }
    let script = format!("{} --version; exec \"${{SHELL:-sh}}\"", sh_quote(&p));
    if cfg!(target_os = "macos") {
        let apple = script.replace('\\', "\\\\").replace('"', "\\\"");
        return detached(Command::new("osascript").args([
            "-e",
            &format!("tell application \"Terminal\" to do script \"{apple}\""),
            "-e",
            "tell application \"Terminal\" to activate",
        ]));
    }
    for term in [
        "x-terminal-emulator",
        "gnome-terminal",
        "konsole",
        "xfce4-terminal",
        "kitty",
        "alacritty",
        "wezterm",
        "xterm",
    ] {
        if let Some(t) = which(term) {
            let mut c = Command::new(t);
            if term == "gnome-terminal" {
                c.arg("--");
            } else if term == "wezterm" {
                c.args(["start", "--"]);
            } else {
                c.arg("-e");
            }
            c.args(["sh", "-c", &script]);
            return detached(&mut c);
        }
    }
    bail!("No terminal emulator found. Run {} from a terminal.", p)
}

/// What uninstalling did, for the user.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Removal {
    pub removed: Vec<PathBuf>,
    /// Paths in the receipt that Rustyard refused to touch.
    pub kept: Vec<PathBuf>,
    pub message: Option<String>,
}

pub fn uninstall(r: &Receipt, paths: &Paths, interactive: bool) -> Result<Removal> {
    let mut out = Removal::default();
    match &r.method {
        Method::Package { manager, package } => {
            manager.command(false, package)?.run(interactive)?;
        }
        Method::Assisted { format } => {
            if cfg!(windows) && matches!(format, Format::Msi | Format::Installer) {
                // Only opens the page; removing it there is up to the user.
                let _ = Command::new("explorer").arg("ms-settings:appsfeatures").spawn();
            }
            out.message = Some(format!(
                "{} was installed by the system installer ({}). Remove it from {}.",
                r.name,
                format.label(),
                match format {
                    Format::Msi | Format::Installer => "the list of installed apps, which Rustyard opened",
                    Format::Pkg => "the location the installer chose",
                    _ => "your distribution's software manager",
                }
            ));
        }
        Method::Managed { .. } => {}
    }
    let (own, kept) = own_files(r, paths);
    out.kept = kept;
    for p in &own {
        clear_left_behind(p.parent(), &aside_prefix(p), 1);
        if fs::symlink_metadata(p).is_ok() {
            remove_path(p)
                .map_err(|e| Error::new(format!("could not remove {} (is it running?): {e}", p.display())))?;
            out.removed.push(p.clone());
        }
    }
    if cfg!(windows) {
        // Only succeeds when the last shortcut in it is gone.
        let _ = fs::remove_dir(&paths.desktop_entries);
    }
    receipts::delete(paths, &r.id)?;
    if !r.replaces.is_empty() {
        crate::replace::sync(paths)?;
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub id: String,
    pub name: String,
    pub installed: String,
    pub latest: String,
}

/// Whether a plan may run without the user approving it: an update the user
/// turned auto-update on for. Only verified, portable downloads that need no
/// administrator rights and open no installer qualify; anything else waits
/// for the user.
pub fn unattended(plan: &Plan) -> bool {
    !plan.elevated
        && plan.verification.is_verified()
        && matches!(
            plan.action,
            Action::Download {
                format: Format::Zip | Format::TarGz | Format::TarXz | Format::Binary | Format::AppImage,
                ..
            }
        )
}

/// Updates known from the (synced) index; costs no network requests.
/// Package-manager installs are updated by their package manager.
pub fn updates(index: &Index, installed: &[Receipt]) -> Vec<Update> {
    installed
        .iter()
        .filter(|r| !matches!(r.method, Method::Package { .. }))
        .filter_map(|r| {
            let latest = index.app(&r.id)?.meta.latest_version.clone()?;
            version::is_newer(&latest, &r.version).then(|| Update {
                id: r.id.clone(),
                name: r.name.clone(),
                installed: r.version.clone(),
                latest,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;
    use crate::platform::Arch;
    use crate::registry::Meta;

    fn app(binaries: &[&str]) -> App {
        App {
            manifest: Manifest::parse(
                &format!(
                    "name = \"Tool\"\nrepository = \"https://github.com/a/tool\"\nbinaries = [{}]",
                    binaries
                        .iter()
                        .map(|b| format!("\"{b}\""))
                        .collect::<Vec<_>>()
                        .join(",")
                ),
                "tool",
            )
            .unwrap(),
            meta: Meta::default(),
        }
    }

    fn ex(p: &str, x: bool) -> Extracted {
        Extracted {
            path: PathBuf::from(p),
            executable: x,
        }
    }

    #[test]
    fn finds_programs() {
        let files = [
            ex("tool-1.0/doc/README.md", false),
            ex("tool-1.0/complete/tool.bash", true),
            ex("tool-1.0/tool", true),
            ex("tool-1.0/libfoo.so", true),
        ];
        assert_eq!(
            find_executables(&app(&[]), &files, Os::Linux),
            [PathBuf::from("tool-1.0/tool")]
        );
        let win = [
            ex("t/tool.exe", false),
            ex("t/uninstall.exe", false),
            ex("t/x.dll", false),
        ];
        assert_eq!(
            find_executables(&app(&[]), &win, Os::Windows),
            [PathBuf::from("t/tool.exe")]
        );
        // Named binaries win even without an executable bit.
        let named = [ex("t/rg", false), ex("t/other", true)];
        assert_eq!(
            find_executables(&app(&["rg"]), &named, Os::Linux),
            [PathBuf::from("t/rg")]
        );
    }

    #[test]
    fn verify_checks() {
        let h = "a".repeat(64);
        let pin = Check {
            pinned: Some(h.clone()),
            ..Check::default()
        };
        assert_eq!(verify(&pin, "f", &h).unwrap(), Verification::RegistryPin);
        assert!(verify(&pin, "f", &"b".repeat(64)).is_err());
        let dig = Check {
            digest: Some(format!("sha256:{h}")),
            ..Check::default()
        };
        assert_eq!(verify(&dig, "f", &h).unwrap(), Verification::GithubDigest);
        assert!(verify(&dig, "f", &"b".repeat(64)).is_err());
        assert_eq!(verify(&Check::default(), "f", &h).unwrap(), Verification::Unverified);
    }

    #[test]
    fn plans_from_index_without_network() {
        let mut a = app(&[]);
        a.meta.latest_version = Some("v1.2.0".into());
        a.meta.assets = vec![
            Asset {
                name: "tool-x86_64-unknown-linux-musl.tar.gz".into(),
                url: "https://github.com/a/tool/releases/download/v1.2.0/tool-x86_64-unknown-linux-musl.tar.gz".into(),
                size: 10,
                digest: Some(format!("sha256:{}", "c".repeat(64))),
            },
            Asset {
                name: "tool-x86_64-pc-windows-msvc.zip".into(),
                url: "https://github.com/a/tool/releases/download/v1.2.0/tool-x86_64-pc-windows-msvc.zip".into(),
                size: 10,
                digest: None,
            },
        ];
        let host = Host {
            platform: Platform {
                os: Os::Linux,
                arch: Arch::X86_64,
            },
            managers: vec![],
            dpkg: false,
            rpm: false,
        };
        let p = plan(&a, &host, &Config::default()).unwrap();
        assert_eq!(p.version, "v1.2.0");
        assert_eq!(p.verification, Verification::GithubDigest);
        assert!(p.is_automatic());
        let mac = Host {
            platform: Platform {
                os: Os::Macos,
                arch: Arch::Aarch64,
            },
            ..host.clone()
        };
        assert!(plan(&a, &mac, &Config::default()).is_err());
        // With Cargo available and a crate known, building from source is the fallback.
        a.meta.crate_name = Some("tool".into());
        let mac_cargo = Host {
            managers: vec![Manager::Cargo],
            ..mac
        };
        let p = plan(&a, &mac_cargo, &Config::default()).unwrap();
        assert!(matches!(
            p.action,
            Action::Package {
                manager: Manager::Cargo,
                ..
            }
        ));
    }

    #[test]
    fn a_missing_check_stops_the_installation() {
        use Verification::*;
        assert!(keeps_promise(PublisherChecksum, Unverified, "x").is_err());
        assert!(keeps_promise(PublisherChecksum, GithubDigest, "x").is_ok());
        assert!(keeps_promise(Unverified, Unverified, "x").is_ok());
    }

    #[test]
    fn someone_elses_program_is_never_removed_or_overwritten() {
        let dir = crate::archive::tests::temp_dir("ours");
        let paths = Paths::under(dir.clone());
        let host = Host {
            platform: Platform::current().unwrap(),
            managers: Vec::new(),
            dpkg: false,
            rpm: false,
        };
        let name = format!("tool{}", host.platform.exe_suffix());
        let app = app(&["tool"]);
        let install = |data: &str| {
            let content = dir.join("content");
            fs::create_dir_all(&content).unwrap();
            fs::write(content.join(&name), data).unwrap();
            let r = Receipt {
                id: app.id().into(),
                name: "Tool".into(),
                version: "1".into(),
                method: Method::Managed { format: Format::Zip },
                source: String::new(),
                verification: Verification::GithubDigest,
                installed_at: 0,
                files: Vec::new(),
                executables: Vec::new(),
                launch: None,
                gui: false,
                replaces: Vec::new(),
            };
            let r = place(&app, &host, &paths, &content, &[ex(&name, true)], r)?;
            receipts::save(&paths, &r)?;
            Ok::<_, Error>(r)
        };
        install("one").unwrap();
        let r = install("two").unwrap();
        let link = paths.bin.join(&name);
        assert_eq!(fs::read_to_string(&link).unwrap(), "two");

        // The user puts their own program there.
        fs::remove_file(&link).unwrap();
        fs::write(&link, "own").unwrap();
        assert!(install("three").unwrap_err().0.contains("was changed"));
        let out = uninstall(&r, &paths, false).unwrap();
        assert_eq!(out.kept, std::slice::from_ref(&link));
        assert_eq!(fs::read_to_string(&link).unwrap(), "own");
        assert!(!paths.apps.join(app.id()).exists());

        // Without that, everything goes, also what an update had to leave.
        fs::remove_file(&link).unwrap();
        let r = install("four").unwrap();
        let left = paths.apps.join(format!(".{}.old-123", app.id()));
        let mine = paths.apps.join(format!(".{}.old-mine", app.id()));
        fs::create_dir_all(&left).unwrap();
        fs::create_dir_all(&mine).unwrap();
        assert!(uninstall(&r, &paths, false).unwrap().kept.is_empty());
        assert!(!link.exists() && !left.exists() && mine.exists());
        fs::remove_dir_all(dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn apps_are_not_taken_from_behind_links() {
        let dir = crate::archive::tests::temp_dir("bundle");
        fs::create_dir_all(dir.join("system/Other.app")).unwrap();
        fs::create_dir_all(dir.join("image")).unwrap();
        std::os::unix::fs::symlink(dir.join("system"), dir.join("image/Applications")).unwrap();
        assert_eq!(find_app_bundle(&dir.join("image")), None);
        fs::create_dir_all(dir.join("image/Tool.app")).unwrap();
        assert_eq!(find_app_bundle(&dir.join("image")), Some(dir.join("image/Tool.app")));
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn libraries_are_not_installed() {
        let mut a = app(&[]);
        a.manifest.kind = Kind::Library;
        let host = Host::detect().unwrap();
        assert!(plan(&a, &host, &Config::default()).unwrap_err().0.contains("cargo add"));
    }

    #[test]
    fn updates_compare_versions() {
        let mut a = app(&[]);
        a.meta.latest_version = Some("v2.0.0".into());
        let index = Index {
            schema: 1,
            generated_at: String::new(),
            apps: vec![a],
            incumbents: vec![],
            rustyard: None,
        };
        let r = Receipt {
            id: "tool".into(),
            name: "Tool".into(),
            version: "v1.0.0".into(),
            method: Method::Managed { format: Format::Zip },
            source: String::new(),
            verification: Verification::Unverified,
            installed_at: 0,
            files: vec![],
            executables: vec![],
            launch: None,
            gui: false,
            replaces: vec![],
        };
        assert_eq!(updates(&index, std::slice::from_ref(&r)).len(), 1);
        let current = Receipt {
            version: "2.0.0".into(),
            ..r
        };
        assert!(updates(&index, &[current]).is_empty());
    }
}

#[cfg(test)]
mod unattended_tests {
    use super::*;

    fn plan(format: Format, verification: Verification, elevated: bool) -> Plan {
        Plan {
            id: "t".into(),
            name: "t".into(),
            version: "1.0.0".into(),
            action: Action::Download {
                url: "https://example.invalid/t".into(),
                file_name: "t".into(),
                size: 1,
                format,
                check: Check {
                    pinned: None,
                    checksum_file: None,
                    digest: None,
                },
            },
            verification,
            notes: Vec::new(),
            elevated,
        }
    }

    #[test]
    fn only_verified_portable_downloads_run_unattended() {
        assert!(unattended(&plan(Format::TarGz, Verification::PublisherChecksum, false)));
        assert!(unattended(&plan(Format::Zip, Verification::GithubDigest, false)));
        assert!(!unattended(&plan(Format::Zip, Verification::Unverified, false)));
        assert!(!unattended(&plan(Format::Msi, Verification::PublisherChecksum, false)));
        assert!(!unattended(&plan(
            Format::Installer,
            Verification::PublisherChecksum,
            false
        )));
        assert!(!unattended(&plan(Format::Zip, Verification::PublisherChecksum, true)));
    }
}
