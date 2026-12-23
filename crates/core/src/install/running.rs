use crate::net;
use crate::paths::Paths;
use crate::receipts::{Method, Receipt};
use crate::version;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) struct Running {
    name: String,
    version: String,
    inside: Vec<u32>,
    copies: Vec<(u32, PathBuf)>,
}

impl Running {
    pub(super) fn before_update(old: &Receipt, paths: &Paths) -> Option<Running> {
        Running::among(programs, old, paths)
    }

    pub(super) fn among(programs: impl Fn() -> Vec<(u32, PathBuf)>, old: &Receipt, paths: &Paths) -> Option<Running> {
        if !matches!(old.method, Method::Managed { .. }) {
            return None;
        }
        let dir = paths.apps.join(&old.id);
        let mut found = Running {
            name: old.name.clone(),
            version: old.version.clone(),
            inside: Vec::new(),
            copies: Vec::new(),
        };
        let mut old_programs = OldPrograms::in_dir(&dir);
        let owned: Vec<&PathBuf> = old.files.iter().chain([&dir]).collect();
        let real = owned.iter().filter_map(|p| fs::canonicalize(p).ok());
        let homes: Vec<PathBuf> = owned.iter().map(|p| p.to_path_buf()).chain(real).collect();
        for (pid, path) in programs() {
            let ours = homes.iter().any(|home| is_below(&path, home))
                || old.executables.iter().any(|link| same_path(&path, link));
            if ours {
                found.inside.push(pid);
            } else if old_programs.include(&path) {
                found.copies.push((pid, path));
            }
        }
        (!found.inside.is_empty() || !found.copies.is_empty()).then_some(found)
    }

    pub(super) fn note(&self, new: &Receipt) -> Option<String> {
        self.note_with(new, &pids())
    }

    pub(super) fn note_with(&self, new: &Receipt, now: &[u32]) -> Option<String> {
        if version::display(&new.version) == version::display(&self.version) {
            return None;
        }
        let runs = |pid: &u32| now.contains(pid);
        let copy = self.copies.iter().find(|(pid, _)| runs(pid)).map(|(_, path)| path);
        if copy.is_none() && !self.inside.iter().any(runs) {
            return None;
        }
        let (name, old, new) = (
            &self.name,
            version::display(&self.version),
            version::display(&new.version),
        );
        Some(match copy {
            Some(path) => format!(
                "{name} {old} is still running from a copy that Rustyard does not update: {}. Quit it and open {name} from Rustyard. If it still says {old}, look in its settings for a way to update that copy.",
                path.display()
            ),
            None => format!("{name} {old} is still running. Quit it and open it again to use {new}."),
        })
    }
}

struct OldPrograms {
    by_size: HashMap<u64, Vec<PathBuf>>,
    hashes: HashMap<PathBuf, Option<String>>,
}

impl OldPrograms {
    fn in_dir(dir: &Path) -> OldPrograms {
        let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                let Ok(meta) = e.metadata() else { continue };
                if meta.is_dir() {
                    stack.push(e.path());
                } else if meta.is_file() && meta.len() > 0 {
                    by_size.entry(meta.len()).or_default().push(e.path());
                }
            }
        }
        OldPrograms {
            by_size,
            hashes: HashMap::new(),
        }
    }

    fn include(&mut self, program: &Path) -> bool {
        let Some(same_size) = fs::metadata(program).ok().and_then(|m| self.by_size.get(&m.len())) else {
            return false;
        };
        let hashes = &mut self.hashes;
        let mut hash = |p: &Path| {
            hashes
                .entry(p.to_path_buf())
                .or_insert_with(|| net::sha256_file(p).ok())
                .clone()
        };
        let Some(wanted) = hash(program) else {
            return false;
        };
        same_size.iter().any(|old| hash(old).as_ref() == Some(&wanted))
    }
}

fn plain(path: &Path) -> PathBuf {
    if !cfg!(windows) {
        return path.to_path_buf();
    }
    let text = path.to_string_lossy().to_lowercase();
    PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
}

fn is_below(path: &Path, dir: &Path) -> bool {
    plain(path).starts_with(plain(dir))
}

fn same_path(a: &Path, b: &Path) -> bool {
    plain(a) == plain(b)
}

pub(super) fn programs() -> Vec<(u32, PathBuf)> {
    let own = std::process::id();
    pids()
        .into_iter()
        .filter(|pid| *pid != own)
        .filter_map(|pid| Some((pid, program_of(pid)?)))
        .collect()
}

#[cfg(windows)]
pub(super) fn pids() -> Vec<u32> {
    use windows::Win32::System::ProcessStatus::EnumProcesses;

    let mut pids = vec![0u32; 1024];
    loop {
        let room = size_of_val(pids.as_slice()) as u32;
        let mut used = 0;
        // SAFETY: `pids` has `room` bytes to write to.
        if unsafe { EnumProcesses(pids.as_mut_ptr(), room, &mut used) }.is_err() {
            return Vec::new();
        }
        if used < room {
            pids.truncate(used as usize / size_of::<u32>());
            return pids;
        }
        pids.resize(pids.len() * 2, 0);
    }
}

#[cfg(windows)]
fn program_of(pid: u32) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows::core::PWSTR;

    let mut name = vec![0u16; 32768];
    let mut length = name.len() as u32;
    // SAFETY: the handle is closed here, and `name` has room for `length` characters.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut length);
        let _ = CloseHandle(process);
        read.ok()?;
    }
    Some(PathBuf::from(std::ffi::OsString::from_wide(&name[..length as usize])))
}

#[cfg(target_os = "macos")]
pub(super) fn pids() -> Vec<u32> {
    // SAFETY: with no buffer it only counts the processes.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let mut pids = vec![0i32; usize::try_from(count).unwrap_or(0) + 64];
    // SAFETY: `pids` has as many bytes as the call is told.
    let count =
        unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size_of_val(pids.as_slice()) as libc::c_int) };
    pids.truncate(usize::try_from(count).unwrap_or(0));
    pids.into_iter().filter_map(|pid| u32::try_from(pid).ok()).collect()
}

// EXTERNAL: macOS gives no path for a program whose file was replaced while it runs.
#[cfg(target_os = "macos")]
fn program_of(pid: u32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;

    let mut name = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: `name` has as many bytes as the call is told.
    let length = unsafe { libc::proc_pidpath(i32::try_from(pid).ok()?, name.as_mut_ptr().cast(), name.len() as u32) };
    name.truncate(usize::try_from(length).ok().filter(|l| *l > 0)?);
    Some(PathBuf::from(std::ffi::OsString::from_vec(name)))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(super) fn pids() -> Vec<u32> {
    fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
        .collect()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn program_of(pid: u32) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{pid}/exe")).ok()
}
