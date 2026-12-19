//! Windows Start menu entries: one per windowed app Rustyard installs, and
//! one for Rustyard itself if the user wants it. Shortcuts are made through
//! the system's own `IShellLink`, so paths are passed as data.

use crate::Result;
use crate::paths::Paths;
use std::path::{Path, PathBuf};

pub fn entry(paths: &Paths, name: &str) -> PathBuf {
    let clean: String = name
        .chars()
        .filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c))
        .collect();
    let clean = clean.trim().trim_end_matches('.');
    let clean = if clean.is_empty() { "App" } else { clean };
    paths.desktop_entries.join(format!("{clean}.lnk"))
}

pub fn own_entry(paths: &Paths) -> PathBuf {
    paths.desktop_entries.with_file_name("Rustyard.lnk")
}

/// Scoop makes a shortcut for the copy it installs, in this user's Start
/// menu, or in everyone's with `scoop install --global`.
fn scoop_made_entry(paths: &Paths, exe: &Path) -> bool {
    let user = paths.desktop_entries.with_file_name("Scoop Apps");
    let everyone = std::env::var_os("ProgramData")
        .map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs\Scoop Apps"));
    crate::self_update::is_scoop_copy(exe)
        && [Some(user), everyone]
            .into_iter()
            .flatten()
            .any(|d| d.join("Rustyard.lnk").exists())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Own {
    Missing,
    /// Opens the copy of Rustyard that is running now.
    Here,
    /// Opens another copy, which still exists.
    Elsewhere,
    /// Opens a copy that is gone.
    Broken,
    /// Scoop made the entry, in its own Scoop Apps folder, and removes it
    /// with Rustyard.
    Scoop,
}

pub fn own_state(paths: &Paths) -> Own {
    let exe = std::env::current_exe().ok();
    let entry = own_entry(paths);
    if !entry.exists() {
        return if exe.as_deref().is_some_and(|e| scoop_made_entry(paths, e)) {
            Own::Scoop
        } else {
            Own::Missing
        };
    }
    match target(&entry) {
        Ok(t) if !t.exists() => Own::Broken,
        Ok(t) if exe.is_some_and(|e| same_file(&e, &t)) => Own::Here,
        _ => Own::Elsewhere,
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub fn add_own(paths: &Paths) -> Result<()> {
    let exe = lasting_target(&std::env::current_exe()?);
    create(&own_entry(paths), &exe, "The Rust app store")
}

/// What a shortcut to `exe` should open. WinGet keeps a portable program in
/// a folder named after its version, `WinGet\Packages\<id>\rustyard-v1.2.3-…`,
/// which the next `winget upgrade` replaces, and links it from
/// `WinGet\Links`, which stays. Without that link (WinGet could not make
/// one), the program itself.
fn lasting_target(exe: &Path) -> PathBuf {
    let parts: Vec<_> = exe.components().collect();
    let is = |i: usize, name: &str| parts[i].as_os_str().eq_ignore_ascii_case(name);
    let packages = (1..parts.len()).find(|&i| is(i - 1, "winget") && is(i, "packages"));
    if let (Some(i), Some(name)) = (packages, exe.file_name()) {
        let link: PathBuf = parts[..i].iter().collect::<PathBuf>().join("Links").join(name);
        if link.exists() {
            return link;
        }
    }
    exe.to_path_buf()
}

pub fn remove_own(paths: &Paths) -> Result<()> {
    let entry = own_entry(paths);
    if entry.exists() {
        std::fs::remove_file(entry)?;
    }
    Ok(())
}

#[cfg(windows)]
mod com {
    use crate::{Error, Result};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoIncrementMTAUsage, CoInitializeEx,
        CoUninitialize, IPersistFile, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{Interface, PCWSTR};

    fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
        s.as_ref().encode_wide().chain([0]).collect()
    }

    /// Keeps COM running until Rustyard ends. Otherwise it stops with the last
    /// helper thread below, and a helper that starts meanwhile can get
    /// CO_E_SERVER_STOPPING inside Explorer's code, which aborts the process.
    fn keep_com_running() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            // SAFETY: needs no COM setup on this thread and leaves it without
            // any. Best effort: on failure COM stops and starts as before.
            let _ = unsafe { CoIncrementMTAUsage() };
        });
    }

    /// Run `f` on a thread of its own, so COM's per-thread setup never
    /// meets the one the window toolkit made.
    fn with_link<T: Send>(f: impl FnOnce(&IShellLinkW) -> windows::core::Result<T> + Send) -> Result<T> {
        keep_com_running();
        std::thread::scope(|s| {
            s.spawn(|| {
                // SAFETY: COM is initialised and released on this thread, and
                // the interface is dropped before it is released.
                unsafe {
                    CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
                    let r = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
                        .and_then(|link| f(&link));
                    CoUninitialize();
                    r
                }
            })
            .join()
            .map_err(|_| Error::new("the Start menu helper stopped unexpectedly"))?
            .map_err(|e| {
                Error::new(format!(
                    "Windows could not handle the Start menu shortcut: {}",
                    e.message()
                ))
            })
        })
    }

    pub fn create(entry: &Path, program: &Path, description: &str) -> Result<()> {
        if let Some(dir) = entry.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let (file, exe, about) = (wide(entry), wide(program), wide(description));
        let dir = wide(program.parent().unwrap_or(Path::new("")));
        // SAFETY: every pointer is a NUL-terminated buffer that outlives the call.
        with_link(|link| unsafe {
            link.SetPath(PCWSTR(exe.as_ptr()))?;
            link.SetWorkingDirectory(PCWSTR(dir.as_ptr()))?;
            link.SetDescription(PCWSTR(about.as_ptr()))?;
            link.cast::<IPersistFile>()?.Save(PCWSTR(file.as_ptr()), true)
        })
    }

    pub fn target(entry: &Path) -> Result<PathBuf> {
        let file = wide(entry);
        // SAFETY: as above; the buffer's length is passed with it.
        with_link(|link| unsafe {
            link.cast::<IPersistFile>()?.Load(PCWSTR(file.as_ptr()), STGM_READ)?;
            let mut buf = [0u16; 1024];
            link.GetPath(&mut buf, std::ptr::null_mut(), 0)?;
            let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            Ok(PathBuf::from(std::ffi::OsString::from_wide(&buf[..len])))
        })
    }
}

#[cfg(windows)]
pub use com::{create, target};

#[cfg(not(windows))]
pub fn create(_: &Path, _: &Path, _: &str) -> Result<()> {
    crate::bail!("the Start menu only exists on Windows")
}

#[cfg(not(windows))]
pub fn target(_: &Path) -> Result<PathBuf> {
    crate::bail!("the Start menu only exists on Windows")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_inside_the_folder() {
        let paths = Paths::under(PathBuf::from("/r"));
        for (name, file) in [
            ("Zed", "Zed.lnk"),
            (r"..\..\evil", "....evil.lnk"),
            ("a: b?", "a b.lnk"),
            ("...", "App.lnk"),
        ] {
            let e = entry(&paths, name);
            assert_eq!(e, paths.desktop_entries.join(file));
            assert!(paths.is_managed(&e));
        }
    }

    #[test]
    fn an_entry_scoop_made_counts_for_the_scoop_copy() {
        let dir = crate::archive::tests::temp_dir("start menu scoop");
        let paths = Paths::under(dir.clone());
        let scoop_copy = Path::new("C:/Users/a/scoop/apps/rustyard/current/rustyard.exe");
        let other = Path::new("C:/Users/a/AppData/Local/Programs/Rustyard/rustyard.exe");
        assert!(!scoop_made_entry(&paths, scoop_copy));
        let scoop = paths.desktop_entries.with_file_name("Scoop Apps").join("Rustyard.lnk");
        assert_eq!(scoop.parent().unwrap().parent(), own_entry(&paths).parent());
        std::fs::create_dir_all(scoop.parent().unwrap()).unwrap();
        std::fs::write(&scoop, "x").unwrap();
        assert!(scoop_made_entry(&paths, scoop_copy));
        assert!(!scoop_made_entry(&paths, other));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn winget_copies_open_through_the_link() {
        let dir = crate::archive::tests::temp_dir("start menu winget");
        let winget = dir.join("Microsoft").join("WinGet");
        let exe = winget
            .join("Packages")
            .join("Rustyard.Rustyard_Microsoft.Winget.Source_8wekyb3d8bbwe")
            .join("rustyard-v1.0.0-x86_64-pc-windows-msvc")
            .join("rustyard.exe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "x").unwrap();
        // No link: WinGet put the folder on PATH instead.
        assert_eq!(lasting_target(&exe), exe);

        let link = winget.join("Links").join("rustyard.exe");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::fs::write(&link, "x").unwrap();
        assert_eq!(lasting_target(&exe), link);

        let elsewhere = dir.join("Downloads").join("rustyard.exe");
        assert_eq!(lasting_target(&elsewhere), elsewhere);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn shortcut_round_trip() {
        let dir = crate::archive::tests::temp_dir("start menu æ 日本");
        let paths = Paths::under(dir.clone());
        assert_eq!(own_state(&paths), Own::Missing);
        add_own(&paths).unwrap();
        assert_eq!(own_state(&paths), Own::Here);

        let other = dir.join("ø.exe");
        std::fs::write(&other, "x").unwrap();
        create(&own_entry(&paths), &other, "test").unwrap();
        assert!(same_file(&target(&own_entry(&paths)).unwrap(), &other));
        assert_eq!(own_state(&paths), Own::Elsewhere);
        std::fs::remove_file(&other).unwrap();
        assert_eq!(own_state(&paths), Own::Broken);

        remove_own(&paths).unwrap();
        assert_eq!(own_state(&paths), Own::Missing);
        std::fs::remove_dir_all(dir).ok();
    }

    /// A thread without COM of its own sees the process's shared apartment,
    /// but only while something keeps that running. Here that may be another
    /// test's shortcut, so a process of its own looks.
    #[cfg(windows)]
    #[test]
    fn com_keeps_running_after_a_shortcut() {
        use windows::Win32::System::Com::{APTTYPE, APTTYPE_MTA, APTTYPEQUALIFIER, CoGetApartmentType};
        const ALONE: &str = "RUSTYARD_TEST_COM_ALONE";
        if std::env::var_os(ALONE).is_none() {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "start_menu::tests::com_keeps_running_after_a_shortcut"])
                .env(ALONE, "1")
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success() && said.contains("1 passed"), "{said}");
            return;
        }
        let dir = crate::archive::tests::temp_dir("start menu com");
        create(&dir.join("a.lnk"), &std::env::current_exe().unwrap(), "test").unwrap();
        let (mut kind, mut qualifier) = (APTTYPE::default(), APTTYPEQUALIFIER::default());
        // SAFETY: both out-pointers are valid locals.
        let seen = unsafe { CoGetApartmentType(&mut kind, &mut qualifier) };
        assert!(
            seen.is_ok() && kind == APTTYPE_MTA,
            "COM stopped with the helper: {seen:?}"
        );
        std::fs::remove_dir_all(dir).ok();
    }
}
