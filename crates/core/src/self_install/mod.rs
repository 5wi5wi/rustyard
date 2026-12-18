//! `rustyard self install`: a lasting home for Rustyard itself on Windows,
//! like Scoop or rustup. Windows ships only a portable zip, and a program run
//! from inside it lives in Temp, where Windows search never finds it. Install
//! copies it to `%LOCALAPPDATA%\Programs\Rustyard`, adds a Start menu
//! shortcut, an entry in Installed apps and the folder to the user PATH.
//! Uninstall takes all of that away again, and nothing else: the apps
//! Rustyard installed stay.

use crate::paths::Paths;
#[cfg(windows)]
use crate::start_menu;
use crate::{Error, Result, self_update};
use std::fs;
use std::path::{Path, PathBuf};

pub use crate::pathenv::{with_dir, with_dir_expanded, without_dir, without_dir_expanded};

/// The entry in Installed apps, under `HKEY_CURRENT_USER`.
pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Rustyard";

const EXE: &str = if cfg!(windows) { "rustyard.exe" } else { "rustyard" };

pub fn installed_exe(paths: &Paths) -> PathBuf {
    paths.own_home.join(EXE)
}

/// Whether `exe` is the copy in Rustyard's own home. Windows paths ignore case.
pub fn is_installed_copy(paths: &Paths, exe: &Path) -> bool {
    let parts = |p: &Path| -> Vec<String> {
        p.components()
            .map(|c| {
                let s = c.as_os_str().to_string_lossy();
                if cfg!(windows) {
                    s.to_lowercase()
                } else {
                    s.into_owned()
                }
            })
            .collect()
    };
    let want = installed_exe(paths);
    parts(exe) == parts(&want) || same_file(exe, &want)
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// A registry value: REG_SZ or REG_DWORD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Number(u32),
}

/// What Installed apps shows for Rustyard. `size_kb` is the program's size.
pub fn uninstall_entry(paths: &Paths, version: &str, size_kb: u32) -> Vec<(&'static str, Value)> {
    let exe = installed_exe(paths).to_string_lossy().into_owned();
    let home = paths.own_home.to_string_lossy().into_owned();
    let uninstall = format!("\"{exe}\" self uninstall");
    let text = |s: &str| Value::Text(s.to_owned());
    vec![
        ("DisplayName", text("Rustyard")),
        ("DisplayVersion", text(version)),
        ("Publisher", text("Rustyard")),
        ("InstallLocation", Value::Text(home)),
        ("UninstallString", text(&uninstall)),
        ("QuietUninstallString", Value::Text(uninstall)),
        ("DisplayIcon", Value::Text(exe)),
        ("URLInfoAbout", text("https://rustyard.store")),
        ("NoModify", Value::Number(1)),
        ("NoRepair", Value::Number(1)),
        ("EstimatedSize", Value::Number(size_kb)),
    ]
}

/// The parts of Windows that install changes besides files.
pub trait System {
    fn set_uninstall_entry(&mut self, values: &[(&'static str, Value)]) -> Result<()>;
    /// Nothing there is fine.
    fn remove_uninstall_entry(&mut self) -> Result<()>;
    /// The per-user PATH, unexpanded.
    fn user_path(&self) -> Result<String>;
    fn set_user_path(&mut self, value: &str) -> Result<()>;
    /// A PATH entry with its `%NAME%` variables filled in. By default unchanged.
    fn expand(&self, entry: &str) -> String {
        entry.to_owned()
    }
    /// Why this system is left alone, said in place of the steps it skips.
    fn left_alone(&self) -> Option<&'static str> {
        None
    }
}

/// Touches neither the registry nor the PATH.
struct Untouched(&'static str);

impl System for Untouched {
    fn set_uninstall_entry(&mut self, _: &[(&'static str, Value)]) -> Result<()> {
        Ok(())
    }

    fn remove_uninstall_entry(&mut self) -> Result<()> {
        Ok(())
    }

    fn user_path(&self) -> Result<String> {
        Ok(String::new())
    }

    fn set_user_path(&mut self, _: &str) -> Result<()> {
        Ok(())
    }

    fn left_alone(&self) -> Option<&'static str> {
        Some(self.0)
    }
}

#[cfg(windows)]
const ISOLATED: &str = "RUSTYARD_HOME is set, so Installed apps and the user PATH were left alone.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub exe: PathBuf,
    /// What was done, one plain sentence each.
    pub steps: Vec<String>,
}

/// Put `from` in Rustyard's home and make Windows know it.
pub fn install_with(paths: &Paths, version: &str, from: &Path, sys: &mut dyn System) -> Result<Installed> {
    let home = &paths.own_home;
    let home_text = home.to_string_lossy().into_owned();
    let exe = installed_exe(paths);
    let mut steps = Vec::new();
    fs::create_dir_all(home)?;

    if same_file(from, &exe) {
        steps.push(format!("Rustyard is already in {home_text}."));
    } else if exe.exists() {
        self_update::swap(from, &exe)?;
        steps.push(format!("Replaced the Rustyard in {home_text} with this one."));
    } else {
        copy_in(from, &exe)?;
        steps.push(format!("Copied Rustyard to {home_text}."));
    }

    #[cfg(windows)]
    {
        start_menu::create(&start_menu::own_entry(paths), &exe, "The Rust app store")?;
        steps.push("Added Rustyard to the Start menu.".to_owned());
    }

    if let Some(why) = sys.left_alone() {
        steps.push(why.to_owned());
    } else {
        set_entry(paths, version, sys)?;
        steps.push("Listed Rustyard in Installed apps, where it can be uninstalled.".to_owned());
        match with_dir_expanded(&sys.user_path()?, &home_text, &|e| sys.expand(e))? {
            Some(path) => {
                // Marker before PATH, so a crash or failure never leaves an
                // unowned entry. Kept across reinstalls: the entry stays Rustyard's.
                fs::write(path_marker(paths), b"")?;
                if let Err(e) = sys.set_user_path(&path) {
                    let _ = fs::remove_file(path_marker(paths));
                    return Err(e);
                }
                steps.push(format!(
                    "Added {home_text} to your user PATH. Newly opened terminals will find rustyard."
                ));
            }
            None => steps.push(format!("{home_text} is already on your user PATH.")),
        }
    }
    Ok(Installed { exe, steps })
}

/// Present only when install put own_home on the user PATH, so uninstall
/// takes away only an entry Rustyard added.
fn path_marker(paths: &Paths) -> PathBuf {
    paths.own_home.join(".added-to-path")
}

fn set_entry(paths: &Paths, version: &str, sys: &mut dyn System) -> Result<()> {
    let size_kb = fs::metadata(installed_exe(paths))?.len().div_ceil(1024);
    sys.set_uninstall_entry(&uninstall_entry(
        paths,
        version,
        u32::try_from(size_kb).unwrap_or(u32::MAX),
    ))
}

/// After a self update of the installed copy: Installed apps shows the new
/// version and size. Nothing installed, nothing changed.
pub fn record_update(paths: &Paths, version: &str, sys: &mut dyn System) -> Result<()> {
    if !installed_exe(paths).exists() || sys.left_alone().is_some() {
        return Ok(());
    }
    set_entry(paths, version, sys)
}

/// [`record_update`] in this user's registry. Only Windows has Installed apps.
pub fn record_update_here(paths: &Paths, version: &str) -> Result<()> {
    #[cfg(windows)]
    if !paths.isolated {
        return record_update(paths, version, &mut Registry::real());
    }
    let _ = (paths, version);
    Ok(())
}

/// Copy under a temporary name first, so `exe` is never half written.
fn copy_in(from: &Path, exe: &Path) -> Result<()> {
    let next = exe.with_file_name(format!(
        "{}{}-{}",
        self_update::next_prefix(exe),
        std::process::id(),
        crate::receipts::now()
    ));
    let placed = fs::copy(from, &next)
        .map_err(Error::from)
        .and_then(|_| crate::install::make_executable(&next))
        .and_then(|()| fs::rename(&next, exe).map_err(Error::from));
    if placed.is_err() {
        let _ = fs::remove_file(&next);
    }
    placed.map_err(|e| Error::new(format!("Rustyard cannot copy itself to {}: {e}", exe.display())))
}

/// Take away what install made. The apps Rustyard installed stay.
pub fn uninstall_with(paths: &Paths, sys: &mut dyn System) -> Result<Vec<String>> {
    let home = &paths.own_home;
    let home_text = home.to_string_lossy().into_owned();
    let exe = installed_exe(paths);
    let was_installed = exe.exists();
    let mut steps = Vec::new();

    #[cfg(windows)]
    if remove_own_shortcut(paths)? {
        steps.push("Removed Rustyard from the Start menu.".to_owned());
    }

    if let Some(why) = sys.left_alone() {
        steps.push(why.to_owned());
    } else {
        sys.remove_uninstall_entry()?;
        if was_installed {
            steps.push("Removed Rustyard from Installed apps.".to_owned());
        }
        let marker = path_marker(paths);
        // Literal entries first, so a user's `%VAR%` entry beside ours stays;
        // expanded only when a PATH editor rewrote ours as `%VAR%`.
        let mut path = sys.user_path()?;
        if marker.exists()
            && let Some(kept) =
                without_dir(&path, &home_text).or_else(|| without_dir_expanded(&path, &home_text, &|e| sys.expand(e)))
        {
            sys.set_user_path(&kept)?;
            steps.push(format!("Removed {home_text} from your user PATH."));
            path = kept;
        }
        let _ = fs::remove_file(&marker);
        // Any entry still naming home, `%VAR%` forms too, is the user's.
        let expand = |entry: &str| sys.expand(entry);
        if matches!(with_dir_expanded(&path, &home_text, &expand), Ok(None)) {
            steps.push(format!(
                "Left {home_text} on your user PATH, because it was there before Rustyard."
            ));
        }
    }

    if was_installed {
        steps.push(delete_exe(&exe)?);
    }
    remove_leftovers(&exe);
    let _ = fs::remove_dir(home);

    if steps.is_empty() {
        steps.push(format!(
            "Rustyard is not installed in {home_text}, so nothing was removed."
        ));
    }
    Ok(steps)
}

/// Removes Rustyard's own shortcut when it opens the installed copy or
/// nothing. One that opens another copy stays.
#[cfg(windows)]
fn remove_own_shortcut(paths: &Paths) -> Result<bool> {
    let entry = start_menu::own_entry(paths);
    if !entry.exists() {
        return Ok(false);
    }
    let Ok(target) = start_menu::target(&entry) else {
        return Ok(false);
    };
    let ours = match (target.canonicalize(), paths.own_home.canonicalize()) {
        (Ok(t), Ok(h)) => t.starts_with(h),
        _ => false,
    };
    if target.exists() && !ours {
        return Ok(false);
    }
    fs::remove_file(&entry)?;
    Ok(true)
}

fn delete_exe(exe: &Path) -> Result<String> {
    #[cfg(windows)]
    if std::env::current_exe().is_ok_and(|me| same_file(&me, exe)) {
        return delete_running(exe);
    }
    fs::remove_file(exe).map_err(|e| Error::new(format!("Rustyard cannot delete {}: {e}", exe.display())))?;
    Ok(format!("Deleted {}.", exe.display()))
}

/// Windows cannot delete a running program, but can move it. It goes to
/// Temp, and a hidden `cmd` deletes it once this program has closed.
#[cfg(windows)]
fn delete_running(exe: &Path) -> Result<String> {
    use std::os::windows::process::CommandExt;
    let parked = std::env::temp_dir().join(format!("rustyard-uninstalled-{}.exe", std::process::id()));
    let _ = fs::remove_file(&parked);
    fs::rename(exe, &parked)
        .map_err(|e| Error::new(format!("Rustyard cannot move {} out of the way: {e}", exe.display())))?;
    let parked_text = parked.to_string_lossy();
    // cmd would read a `"` or `%` in the path as its own syntax.
    if parked_text.contains(['"', '%']) {
        return Ok(format!(
            "Moved the running Rustyard to {parked_text}, where Windows clears temporary files."
        ));
    }
    let deleted = std::process::Command::new("cmd")
        .args(["/d", "/c"])
        .raw_arg(format!("ping -n 3 127.0.0.1 >nul & del /f /q \"{parked_text}\""))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(crate::platform::CREATE_NO_WINDOW)
        .spawn();
    Ok(match deleted {
        Ok(_) => format!("Deleted {}. The running copy goes once it closes.", exe.display()),
        Err(_) => format!("Moved the running Rustyard to {parked_text}, where Windows clears temporary files."),
    })
}

/// What self update left beside the program: old copies and half-made new ones.
fn remove_leftovers(exe: &Path) {
    let prefixes = [self_update::aside_prefix(exe), self_update::next_prefix(exe)];
    let Some(entries) = exe.parent().and_then(|d| fs::read_dir(d).ok()) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if prefixes.iter().any(|p| name.starts_with(p.as_str())) {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// Install `from` as this user's Rustyard.
#[cfg(windows)]
pub fn install(paths: &Paths, version: &str, from: &Path) -> Result<Installed> {
    if paths.isolated {
        install_with(paths, version, from, &mut Untouched(ISOLATED))
    } else {
        install_with(paths, version, from, &mut Registry::real())
    }
}

#[cfg(not(windows))]
pub fn install(_: &Paths, _: &str, _: &Path) -> Result<Installed> {
    crate::bail!(
        "`rustyard self install` is for Windows. On macOS and Linux, install Rustyard through your package manager or the download."
    )
}

/// Remove this user's installed Rustyard.
pub fn uninstall(paths: &Paths) -> Result<Vec<String>> {
    #[cfg(windows)]
    if !paths.isolated {
        return uninstall_with(paths, &mut Registry::real());
    }
    #[cfg(windows)]
    let why = ISOLATED;
    #[cfg(not(windows))]
    let why = "Only Windows has Installed apps and a user PATH in the registry.";
    uninstall_with(paths, &mut Untouched(why))
}

/// Installed apps and the user PATH in `HKEY_CURRENT_USER`. The keys are
/// fields so tests can use a throwaway key.
#[cfg(windows)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registry {
    pub uninstall_key: String,
    pub environment_key: String,
}

#[cfg(windows)]
impl Registry {
    pub fn real() -> Registry {
        Registry {
            uninstall_key: UNINSTALL_KEY.to_owned(),
            environment_key: crate::pathenv::user_path::ENVIRONMENT.to_owned(),
        }
    }
}

#[cfg(windows)]
impl System for Registry {
    fn set_uninstall_entry(&mut self, values: &[(&'static str, Value)]) -> Result<()> {
        reg::set_values(&self.uninstall_key, values)
    }

    fn remove_uninstall_entry(&mut self) -> Result<()> {
        reg::delete_tree(&self.uninstall_key)
    }

    fn user_path(&self) -> Result<String> {
        crate::pathenv::user_path::read(&self.environment_key)
    }

    fn set_user_path(&mut self, value: &str) -> Result<()> {
        use crate::pathenv::user_path;
        user_path::write(&self.environment_key, value)?;
        if self.environment_key == user_path::ENVIRONMENT {
            user_path::announce();
        }
        Ok(())
    }

    /// Windows' own expansion; on failure the entry as written.
    fn expand(&self, entry: &str) -> String {
        use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
        use windows::core::PCWSTR;
        let src: Vec<u16> = entry.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `src` is NUL-terminated; a size query with no buffer.
        let needed = unsafe { ExpandEnvironmentStringsW(PCWSTR(src.as_ptr()), None) };
        if needed == 0 {
            return entry.to_owned();
        }
        let mut buf = vec![0u16; needed as usize];
        // SAFETY: `buf` holds the `needed` characters Windows asked for.
        let written = unsafe { ExpandEnvironmentStringsW(PCWSTR(src.as_ptr()), Some(&mut buf)) };
        if written == 0 || written > needed {
            return entry.to_owned();
        }
        buf.truncate(written as usize);
        while buf.last() == Some(&0) {
            buf.pop();
        }
        String::from_utf16(&buf).unwrap_or_else(|_| entry.to_owned())
    }
}

#[cfg(windows)]
mod reg {
    use super::Value;
    use crate::{Error, Result};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn check(code: WIN32_ERROR, doing: &str) -> Result<()> {
        if code == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(Error::new(format!(
                "could not {doing} Rustyard's entry in Installed apps (Windows error {})",
                code.0
            )))
        }
    }

    struct Key(HKEY);

    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: the key was opened by `set_values` and is closed only here.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    pub fn set_values(key: &str, values: &[(&'static str, Value)]) -> Result<()> {
        let name = wide(key);
        let mut handle = HKEY::default();
        // SAFETY: `name` is NUL-terminated and outlives the call; `handle` is
        // written only on success and closed by Drop.
        let code = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(name.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut handle,
                None,
            )
        };
        check(code, "create")?;
        let key = Key(handle);
        for (value_name, value) in values {
            let value_name = wide(value_name);
            let (kind, data): (_, Vec<u8>) = match value {
                Value::Text(s) => (REG_SZ, wide(s).iter().flat_map(|c| c.to_le_bytes()).collect()),
                Value::Number(n) => (REG_DWORD, n.to_le_bytes().to_vec()),
            };
            // SAFETY: `value_name` is NUL-terminated; `data` is the value's bytes.
            let code = unsafe { RegSetValueExW(key.0, PCWSTR(value_name.as_ptr()), None, kind, Some(&data)) };
            check(code, "write")?;
        }
        Ok(())
    }

    /// Deletes the key and everything under it. A missing key is fine.
    pub fn delete_tree(key: &str) -> Result<()> {
        let name = wide(key);
        // SAFETY: `name` is NUL-terminated and outlives the call.
        let code = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(name.as_ptr())) };
        if code == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        check(code, "remove")
    }
}

#[cfg(test)]
mod tests;
