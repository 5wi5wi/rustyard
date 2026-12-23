#![cfg_attr(not(windows), allow(dead_code))]

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

// EXTERNAL: Rustyard 0.19.1 and 0.20.0 wrote one mark with exactly this name.
const STARTED: &str = "renderer-dx12-start";
const FAILED: &str = "renderer-dx12-failed";

static NEXT_MARK: AtomicU64 = AtomicU64::new(0);

static LIVE: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// EXTERNAL: A Windows driver can fail DX12 with a panic or by ending the process, and iced can fall back from neither.
pub struct Marks {
    dir: PathBuf,
    version: String,
    own: Mutex<Option<(PathBuf, File)>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    User,
    Dx12,
    Software { last_start_died: bool },
}

pub fn user_chose(set: impl Fn(&str) -> bool) -> bool {
    ["WGPU_BACKEND", "ICED_BACKEND"].into_iter().any(set)
}

impl Marks {
    pub fn new(dir: impl Into<PathBuf>) -> Marks {
        Marks::for_version(dir, env!("CARGO_PKG_VERSION"))
    }

    pub fn for_version(dir: impl Into<PathBuf>, version: &str) -> Marks {
        Marks {
            dir: dir.into(),
            version: version.to_string(),
            own: Mutex::new(None),
        }
    }

    fn failed_in_this_version(&self) -> bool {
        fs::read_to_string(self.dir.join(FAILED)).is_ok_and(|v| v.trim() == self.version)
    }

    pub fn choose(&self, user_chose: bool) -> Choice {
        if user_chose {
            return Choice::User;
        }
        if self.sweep_dead_starts() {
            self.fail();
            return Choice::Software { last_start_died: true };
        }
        if self.failed_in_this_version() {
            return Choice::Software { last_start_died: false };
        }
        self.mark_start();
        Choice::Dx12
    }

    pub fn dx12_unconfirmed(&self) -> bool {
        lock(&self.own).is_some()
    }

    pub fn confirm(&self) {
        self.release(true);
    }

    pub fn fail(&self) {
        let _ = fs::write(self.dir.join(FAILED), &self.version);
        self.confirm();
    }

    fn sweep_dead_starts(&self) -> bool {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return false;
        };
        let live = lock(&LIVE);
        let mut died = false;
        for entry in entries.flatten() {
            let path = entry.path();
            let is_start = entry.file_name().to_str().is_some_and(|n| n.starts_with(STARTED));
            // EXTERNAL: Windows refuses to delete a file that a running program holds open without sharing.
            if is_start && !live.contains(&path) && fs::remove_file(&path).is_ok() {
                died = true;
            }
        }
        died
    }

    fn mark_start(&self) {
        let n = NEXT_MARK.fetch_add(1, Ordering::Relaxed);
        let path = self.dir.join(format!("{STARTED}-{}-{n}", std::process::id()));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // EXTERNAL: Windows deletes a file through an open handle only when it was opened with DELETE access.
            options.access_mode(win::GENERIC_WRITE | win::DELETE).share_mode(0);
        }
        let Ok(file) = fs::create_dir_all(&self.dir).and_then(|()| options.open(&path)) else {
            return;
        };
        lock(&LIVE).insert(path.clone());
        if let Some((old, _)) = lock(&self.own).replace((path, file)) {
            lock(&LIVE).remove(&old);
        }
    }

    fn release(&self, remove: bool) {
        let Some((path, file)) = lock(&self.own).take() else {
            return;
        };
        #[cfg(windows)]
        let deleted = remove && win::delete_on_close(&file);
        #[cfg(not(windows))]
        let deleted = false;
        drop(file);
        if remove && !deleted {
            let _ = fs::remove_file(&path);
        }
        lock(&LIVE).remove(&path);
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::fs::File;
    use std::os::windows::io::AsRawHandle;

    pub const GENERIC_WRITE: u32 = 0x4000_0000;
    pub const DELETE: u32 = 0x0001_0000;
    const FILE_DISPOSITION_INFO: i32 = 4;

    #[repr(C)]
    struct FileDispositionInfo {
        delete_file: u8,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetFileInformationByHandle(file: *mut c_void, class: i32, info: *const c_void, size: u32) -> i32;
    }

    pub fn delete_on_close(file: &File) -> bool {
        let info = FileDispositionInfo { delete_file: 1 };
        // SAFETY: the handle is open for the call and `info` outlives it.
        unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FILE_DISPOSITION_INFO,
                (&raw const info).cast(),
                size_of::<FileDispositionInfo>() as u32,
            ) != 0
        }
    }
}

impl Drop for Marks {
    fn drop(&mut self) {
        self.release(false);
    }
}

pub fn relaunch_command(exe: &Path, args: impl IntoIterator<Item = OsString>) -> Command {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .env("ICED_BACKEND", "tiny-skia")
        .env_remove("WGPU_BACKEND");
    cmd
}

pub fn log_path(data: &Path) -> PathBuf {
    data.join("rustyard.log")
}

pub fn log_line(path: &Path, message: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut file = fs::OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{secs} {}", message.replace(['\r', '\n'], " "))
}

struct State {
    marks: Marks,
    log: PathBuf,
}

static STATE: OnceLock<State> = OnceLock::new();

pub fn install(data: PathBuf, user_chose: bool) -> Choice {
    let marks = Marks::new(&data);
    let choice = marks.choose(user_chose);
    let _ = STATE.set(State {
        marks,
        log: log_path(&data),
    });
    choice
}

pub fn log_file() -> Option<&'static Path> {
    STATE.get().map(|s| s.log.as_path())
}

pub fn log(message: &str) {
    if let Some(path) = log_file() {
        let _ = log_line(path, message);
    }
}

pub fn confirm_started() {
    if let Some(s) = STATE.get() {
        s.marks.confirm();
    }
}

pub fn retry_in_software(why: &str, detached: bool) -> bool {
    let Some(s) = STATE.get().filter(|s| s.marks.dx12_unconfirmed()) else {
        return false;
    };
    s.marks.fail();
    log(&format!(
        "DX12 failed while starting: {why}; retrying with the software renderer"
    ));
    std::env::current_exe().is_ok_and(|exe| {
        let mut cmd = relaunch_command(&exe, std::env::args_os().skip(1));
        #[cfg(windows)]
        if detached {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        #[cfg(not(windows))]
        let _ = detached;
        cmd.spawn().is_ok()
    })
}

#[cfg(test)]
mod tests;
