//! A Windows driver can fail DX12 in ways iced cannot fall back from: a
//! panic, or the process dying outright. A mark on disk is left while a
//! DX12 start has shown no frame, so the next start (or a relaunch right
//! away) uses software rendering instead. The failure is remembered for this
//! version only: an update may bring a wgpu that works with the driver.
#![cfg_attr(not(windows), allow(dead_code))]

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

const STARTED: &str = "renderer-dx12-start";
const FAILED: &str = "renderer-dx12-failed";

pub struct Marks {
    dir: PathBuf,
    version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// `WGPU_BACKEND` or `ICED_BACKEND` was set: left as it is.
    User,
    Dx12,
    Software {
        last_start_died: bool,
    },
}

impl Marks {
    pub fn new(dir: impl Into<PathBuf>) -> Marks {
        Marks::for_version(dir, env!("CARGO_PKG_VERSION"))
    }

    pub fn for_version(dir: impl Into<PathBuf>, version: &str) -> Marks {
        Marks {
            dir: dir.into(),
            version: version.to_string(),
        }
    }

    fn failed_in_this_version(&self) -> bool {
        fs::read_to_string(self.dir.join(FAILED)).is_ok_and(|v| v.trim() == self.version)
    }

    pub fn choose(&self, user_chose: bool) -> Choice {
        if user_chose {
            return Choice::User;
        }
        if self.failed_in_this_version() {
            return Choice::Software { last_start_died: false };
        }
        if self.dx12_unconfirmed() {
            self.fail();
            return Choice::Software { last_start_died: true };
        }
        let _ = fs::create_dir_all(&self.dir).and_then(|()| fs::write(self.dir.join(STARTED), b""));
        Choice::Dx12
    }

    pub fn dx12_unconfirmed(&self) -> bool {
        self.dir.join(STARTED).exists()
    }

    pub fn confirm(&self) {
        let _ = fs::remove_file(self.dir.join(STARTED));
    }

    pub fn fail(&self) {
        let _ = fs::write(self.dir.join(FAILED), &self.version);
        self.confirm();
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

/// Unix seconds, a space, and the message on one line.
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

/// Marks and log live in `data`; the first call wins.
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

/// The window has shown its first frame.
pub fn confirm_started() {
    if let Some(s) = STATE.get() {
        s.marks.confirm();
    }
}

/// While a DX12 start is unconfirmed: never use DX12 again and start a
/// software-rendered copy with the same arguments. True once that copy runs.
/// `detached`: this process has no console, so the copy must not get one.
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
