//! The old program is never touched. Its *name* changes meaning in terminals
//! people type in: either it opens the new app, or it is retired and says
//! what to use instead. Programs and scripts that start on their own keep
//! getting the original, because they do not read shell aliases. (A
//! PowerShell script run from an open window shares that window's aliases.)
//!
//! What is replaced lives in the receipts. From those, [`sync`] generates one
//! file per shell family in Rustyard's own directory, and keeps one marked
//! line in the user's shell profile that loads it. With nothing replaced,
//! both are gone again.

use crate::manifest::Relation;
use crate::paths::Paths;
use crate::pkgmgr::which;
use crate::receipts::{self, Method, Receipt};
use crate::registry::App;
use crate::{Error, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// The old name opens the new app.
    #[default]
    Redirect,
    /// The old name stops working and points to the new one.
    Retire,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Takeover {
    pub command: String,
    pub mode: Mode,
    /// What the new app is started with: a path, or a name on PATH.
    pub program: String,
}

impl Takeover {
    fn new_name(&self) -> String {
        Path::new(&self.program)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.program.clone())
    }
}

const MARKER: &str = "# Rustyard: replaced program names";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Sh,
    Fish,
    PowerShell,
}

struct Profile {
    family: Family,
    file: PathBuf,
}

fn generated(paths: &Paths, family: Family) -> PathBuf {
    paths.data.join(match family {
        Family::Sh => "replace.sh",
        Family::Fish => "replace.fish",
        Family::PowerShell => "replace.ps1",
    })
}

fn launch_command(r: &Receipt, app: &App) -> Result<String> {
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().into_owned());
    let main = r.launch.as_deref().and_then(stem);
    if let Some(p) = r.executables.iter().find(|p| stem(p) == main).or(r.executables.first()) {
        return Ok(p.to_string_lossy().into_owned());
    }
    if let Method::Package { .. } = r.method {
        let name = app.manifest.binaries.first().map_or(r.id.as_str(), String::as_str);
        return Ok(name.to_string());
    }
    bail!(
        "{} does not install a terminal command, so an old name cannot open it",
        r.name
    )
}

/// How the app relates to the programs whose names [`names`] takes over;
/// `None` when there are no names to take over.
pub fn relation<'a>(found: impl Iterator<Item = (Relation, &'a [String])> + Clone) -> Option<Relation> {
    [Relation::Direct, Relation::Partial].into_iter().find(|wanted| {
        found
            .clone()
            .any(|(rel, commands)| rel == *wanted && !commands.is_empty())
    })
}

/// The old names to take over, given how the app relates to each program
/// found here and the names that program has. Partial alternatives only
/// count when no direct one has a name.
pub fn names<'a>(found: impl Iterator<Item = (Relation, &'a [String])> + Clone) -> Vec<String> {
    let wanted = relation(found.clone());
    found
        .filter(|(rel, _)| Some(*rel) == wanted)
        .flat_map(|(_, commands)| commands.iter().cloned())
        .collect()
}

pub fn can_take_over(r: &Receipt, app: &App) -> bool {
    launch_command(r, app).is_ok()
}

/// After an update the program may have moved. True if the shells need to know.
pub(crate) fn refresh(r: &mut Receipt, app: &App) -> bool {
    if r.replaces.is_empty() {
        return false;
    }
    let Ok(program) = launch_command(r, app) else {
        return false;
    };
    let moved = r.replaces.iter().any(|t| t.program != program);
    for t in &mut r.replaces {
        t.program.clone_from(&program);
    }
    moved
}

/// Let the installed `app` take over `commands`. Returns what changed, in
/// words. A name belongs to one app at a time; the latest choice wins.
pub fn apply(paths: &Paths, app: &App, commands: &[String], mode: Mode) -> Result<String> {
    let Some(mut r) = receipts::load(paths, app.id()) else {
        bail!("{} is not installed", app.manifest.name);
    };
    let program = launch_command(&r, app)?;
    let commands: Vec<&String> = commands
        .iter()
        .filter(|c| crate::manifest::is_valid_binary(c))
        .collect();
    if commands.is_empty() {
        bail!("{} has nothing to replace on this computer", app.manifest.name);
    }
    let before_all = receipts::load_all(paths);
    for mut other in before_all.clone() {
        let before = other.replaces.len();
        other.replaces.retain(|t| !commands.contains(&&t.command));
        if other.id != r.id && other.replaces.len() != before {
            receipts::save(paths, &other)?;
        }
    }
    r.replaces.retain(|t| !commands.contains(&&t.command));
    r.replaces.extend(commands.iter().map(|c| Takeover {
        command: c.to_string(),
        mode,
        program: program.clone(),
    }));
    receipts::save(paths, &r)?;
    let names = quoted(commands.iter().map(|c| c.as_str()));
    let new = r.replaces[r.replaces.len() - 1].new_name();
    let blocked = match sync(paths) {
        Ok(b) => b,
        Err(e) => {
            // Nothing half-done: put the previous choices back.
            for r in &before_all {
                receipts::save(paths, r)?;
            }
            let _ = sync(paths);
            return Err(e);
        }
    };
    let effect = match mode {
        Mode::Redirect => format!("In new terminals, {names} now opens {}.", r.name),
        Mode::Retire => format!("In new terminals, {names} is retired; use `{new}` instead."),
    };
    Ok(match blocked {
        None => effect,
        Some(why) => why,
    })
}

pub fn restore(paths: &Paths, id: &str) -> Result<String> {
    let Some(mut r) = receipts::load(paths, id) else {
        bail!("`{id}` is not installed");
    };
    if r.replaces.is_empty() {
        bail!("{} has not replaced anything", r.name);
    }
    let names = quoted(r.replaces.iter().map(|t| t.command.as_str()));
    r.replaces.clear();
    receipts::save(paths, &r)?;
    sync(paths)?;
    Ok(format!(
        "In new terminals, {names} opens the original again. {} is still installed.",
        r.name
    ))
}

fn quoted<'a>(names: impl Iterator<Item = &'a str>) -> String {
    names.map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")
}

/// Bring the generated files and profiles in line with the receipts.
/// Returns why replacing cannot take effect yet, if the system prevents it.
pub fn sync(paths: &Paths) -> Result<Option<String>> {
    let takeovers: Vec<Takeover> = receipts::load_all(paths).into_iter().flat_map(|r| r.replaces).collect();
    let mut blocked = None;
    let mut profiles = Vec::new();
    if !paths.isolated {
        for p in profiles_here() {
            // PowerShell reports an error on every start if a profile exists
            // that its policy forbids, so none is written until it may run.
            if p.0.family == Family::PowerShell && !takeovers.is_empty() && !p.1() {
                blocked = Some(BLOCKED.to_string());
                continue;
            }
            profiles.push(p.0);
        }
    }
    write(paths, &takeovers, &profiles)?;
    Ok(blocked)
}

/// What the user can run to let their own PowerShell profile load.
pub const ALLOW_COMMAND: &str = "Set-ExecutionPolicy -Scope CurrentUser RemoteSigned";

const BLOCKED: &str = "Windows PowerShell does not run profile scripts on this computer, so the old name \
    still opens the old program there. To allow your own scripts, run \
    `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned` in PowerShell, then reopen Rustyard.";

/// Whether replacing would work now; `Some` explains what stops it.
pub fn blocked() -> Option<String> {
    profiles_here()
        .iter()
        .any(|(p, allowed)| p.family == Family::PowerShell && !allowed())
        .then(|| BLOCKED.to_string())
}

type Allowed = Box<dyn Fn() -> bool>;

/// Profiles of the shells on this computer, and whether they may run.
fn profiles_here() -> Vec<(Profile, Allowed)> {
    let mut out: Vec<(Profile, Allowed)> = Vec::new();
    let Some(home) = dirs::home_dir() else { return out };
    let mut add = |family, file, allowed: Allowed| out.push((Profile { family, file }, allowed));
    if cfg!(windows) {
        if let Some(docs) = dirs::document_dir() {
            for (exe, dir) in [("powershell", "WindowsPowerShell"), ("pwsh", "PowerShell")] {
                if which(exe).is_some() {
                    add(
                        Family::PowerShell,
                        docs.join(dir).join("profile.ps1"),
                        Box::new(move || scripts_allowed(exe)),
                    );
                }
            }
        }
        // Git Bash, for those who have set it up.
        if home.join(".bashrc").exists() {
            add(Family::Sh, home.join(".bashrc"), Box::new(|| true));
        }
        return out;
    }
    let shell = std::env::var("SHELL").unwrap_or_default();
    for (name, file) in [("bash", ".bashrc"), ("zsh", ".zshrc")] {
        if shell.ends_with(name) || home.join(file).exists() {
            add(Family::Sh, home.join(file), Box::new(|| true));
        }
    }
    // Terminals on macOS start bash as a login shell, which skips .bashrc.
    if cfg!(target_os = "macos") && home.join(".bash_profile").exists() {
        add(Family::Sh, home.join(".bash_profile"), Box::new(|| true));
    }
    let fish = home.join(".config").join("fish");
    if shell.ends_with("fish") || fish.exists() {
        add(Family::Fish, fish.join("config.fish"), Box::new(|| true));
    }
    out
}

/// Asks PowerShell for its own policy; Rustyard never changes it.
fn scripts_allowed(exe: &str) -> bool {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", "Get-ExecutionPolicy"])
        // Inherited from a parent PowerShell, these describe that process.
        .env_remove("PSExecutionPolicyPreference")
        .env_remove("PSModulePath");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::platform::CREATE_NO_WINDOW);
    }
    cmd.output().is_ok_and(|o| {
        let policy = String::from_utf8_lossy(&o.stdout).trim().to_lowercase();
        ["remotesigned", "unrestricted", "bypass"].contains(&policy.as_str())
    })
}

fn write(paths: &Paths, takeovers: &[Takeover], profiles: &[Profile]) -> Result<()> {
    for family in [Family::Sh, Family::Fish, Family::PowerShell] {
        let file = generated(paths, family);
        let native = (family == Family::PowerShell) == cfg!(windows);
        let used = native || profiles.iter().any(|p| p.family == family);
        if !takeovers.is_empty() && used {
            receipts::write_atomic(&file, script(family, takeovers).as_bytes())?;
        } else if file.exists() {
            fs::remove_file(&file)?;
        }
    }
    for p in profiles {
        let line = (!takeovers.is_empty()).then(|| load_line(p.family, &generated(paths, p.family)));
        edit_profile(&p.file, line.as_deref())?;
    }
    Ok(())
}

/// Set or remove Rustyard's one line, leaving everything else as it is.
fn edit_profile(file: &Path, line: Option<&str>) -> Result<()> {
    let old = match fs::read(file) {
        Ok(b) => String::from_utf8(b).map_err(|_| {
            Error::new(format!(
                "{} is not UTF-8 text, so Rustyard left it alone",
                file.display()
            ))
        })?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    if line.is_some_and(|l| old.lines().any(|x| x == l)) {
        return Ok(());
    }
    let mut new: String = old.split_inclusive('\n').filter(|l| !l.contains(MARKER)).collect();
    if let Some(l) = line {
        if !new.is_empty() && !new.ends_with('\n') {
            new.push('\n');
        }
        new.push_str(l);
        new.push('\n');
    }
    if new == old {
        return Ok(());
    }
    let symlink = fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_symlink());
    if new.is_empty() && !symlink {
        // Only Rustyard's line was in it. A symlink is kept and its target
        // emptied below: the link belongs to someone's dotfiles setup.
        fs::remove_file(file)?;
        return Ok(());
    }
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    // Through a temp file next to the link's target, so a symlink into a
    // dotfiles folder stays a link and a failed write never empties it.
    write_profile(file, new.as_bytes())?;
    Ok(())
}

fn write_profile(file: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    write_profile_with(file, |f| f.write_all(bytes))
}

/// Write a profile without a moment where it is empty: a temp file beside
/// the real one replaces it, or, when that cannot be done (no temp file, a
/// hard-linked profile, a refused replace), a backup is kept before writing
/// in place.
fn write_profile_with(file: &Path, write: impl FnOnce(&mut fs::File) -> std::io::Result<()>) -> Result<()> {
    let named = |e: Error| Error::new(format!("could not write {}: {e}", file.display()));
    let real = match fs::canonicalize(file) {
        Ok(p) => p,
        // A new profile, or a link to a file not there yet: nothing to lose.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return write_in_place(file, write).map_err(named);
        }
        Err(e) => return Err(named(e.into())),
    };
    // A rename would replace a read-only profile the user protected, which
    // an in-place write never did.
    if let Err(e) = fs::OpenOptions::new().write(true).open(&real) {
        return Err(named(e.into()));
    }
    // Dotfiles on Windows are often hard links (symlinks need admin there).
    // A replace would cut this name off from the others, so write in place.
    if link_count(&real) > 1 {
        backup_once(file, &real);
        return write_in_place(&real, write).map_err(named);
    }
    let meta = fs::metadata(&real).map_err(|e| named(e.into()))?;
    let name = real.file_name().unwrap_or_default().to_string_lossy();
    let tmp = real.with_file_name(format!("{name}.rustyard-tmp{}", std::process::id()));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        // Born with the profile's mode, so a 0600 profile's text is never
        // readable by others, even for a moment.
        opts.mode(meta.permissions().mode() & 0o7777);
    }
    let mut f = match opts.open(&tmp) {
        Ok(f) => f,
        Err(_) => {
            // Read-only folder, or something in the way.
            backup_once(file, &real);
            return write_in_place(&real, write).map_err(named);
        }
    };
    let written = (|| -> Result<()> {
        write(&mut f)?;
        f.sync_all()?;
        drop(f);
        // Again: the umask may have cleared bits the profile has.
        fs::set_permissions(&tmp, meta.permissions())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // Best effort: only root may give a file away, and a profile we
            // can write is usually ours already.
            let _ = std::os::unix::fs::chown(&tmp, Some(meta.uid()), Some(meta.gid()));
        }
        Ok(())
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(named(e));
    }
    if replace_file(&real, &tmp).is_err() {
        // A profile the user may write but not delete, for one. The new text
        // is in the temp file already, so copy it over the profile instead.
        backup_once(file, &real);
        let copied = copy_in_place(&real, &tmp);
        let _ = fs::remove_file(&tmp);
        return copied.map_err(named);
    }
    Ok(())
}

/// Keep a copy of the profile before it is written in place. The backup
/// holds the user's own text, so one already there is never replaced. Best
/// effort: when the folder refuses it, writing in place is nothing worse
/// than before temp files were used.
fn backup_once(file: &Path, real: &Path) {
    let mut bak = file.as_os_str().to_owned();
    bak.push(".rustyard-bak");
    if fs::symlink_metadata(&bak).is_err() {
        let _ = fs::copy(real, &bak);
    }
}

fn copy_in_place(real: &Path, tmp: &Path) -> Result<()> {
    let mut from = fs::File::open(tmp)?;
    let mut to = fs::OpenOptions::new().write(true).truncate(true).open(real)?;
    std::io::copy(&mut from, &mut to)?;
    to.sync_all()?;
    Ok(())
}

/// How many names the file has; 1 when that cannot be read.
#[cfg(unix)]
fn link_count(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).map_or(1, |m| m.nlink())
}

/// How many names the file has; 1 when that cannot be read.
#[cfg(windows)]
fn link_count(path: &Path) -> u64 {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
    let Ok(f) = fs::File::open(path) else { return 1 };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle belongs to `f`, which stays open for the call;
    // `info` is a valid, writable struct.
    let read = unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut info) };
    if read.is_ok() {
        u64::from(info.nNumberOfLinks)
    } else {
        1
    }
}

#[cfg(not(any(unix, windows)))]
fn link_count(_: &Path) -> u64 {
    1
}

fn write_in_place(file: &Path, write: impl FnOnce(&mut fs::File) -> std::io::Result<()>) -> Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(file)?;
    write(&mut f)?;
    f.sync_all()?;
    Ok(())
}

/// Put `tmp` in `real`'s place. ReplaceFileW keeps the profile's ACL, owner
/// and attributes such as hidden; a plain rename is the fallback.
#[cfg(windows)]
fn replace_file(real: &Path, tmp: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW};
    use windows::core::PCWSTR;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (r, t) = (wide(real), wide(tmp));
    // SAFETY: both names are NUL-terminated and outlive the call; the
    // backup name and the reserved pointers are null, as the API allows.
    let replaced = unsafe {
        ReplaceFileW(
            PCWSTR(r.as_ptr()),
            PCWSTR(t.as_ptr()),
            PCWSTR::null(),
            REPLACEFILE_IGNORE_MERGE_ERRORS,
            None,
            None,
        )
    };
    if replaced.is_err() {
        fs::rename(tmp, real)?;
    }
    Ok(())
}

#[cfg(not(windows))]
fn replace_file(real: &Path, tmp: &Path) -> Result<()> {
    fs::rename(tmp, real)?;
    Ok(())
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn fish_quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn ps_quote(s: &str) -> String {
    // PowerShell also treats typographic quotes as quotes.
    let mut out = String::from("'");
    for c in s.chars() {
        if matches!(c, '\'' | '‘' | '’' | '‚' | '‛') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

fn load_line(family: Family, file: &Path) -> String {
    let path = file.to_string_lossy();
    match family {
        Family::Sh => {
            let q = sh_quote(&path.replace('\\', "/"));
            format!("[ -f {q} ] && . {q} {MARKER}")
        }
        Family::Fish => {
            let q = fish_quote(&path);
            format!("test -f {q}; and source {q} {MARKER}")
        }
        Family::PowerShell => {
            // Windows PowerShell may misread non-ASCII user names in a
            // profile, so the usual location is written without one.
            let local = dirs::data_local_dir().and_then(|d| file.strip_prefix(d).ok().map(Path::to_path_buf));
            let q = match local {
                Some(rest) => format!("\"$env:LOCALAPPDATA\\{}\"", rest.display()),
                None => ps_quote(&path),
            };
            format!("if (Test-Path {q}) {{ . {q} }} {MARKER}")
        }
    }
}

fn script(family: Family, takeovers: &[Takeover]) -> String {
    let mut s = String::new();
    match family {
        Family::Sh => {
            s.push_str(
                "# Generated by Rustyard; changes are overwritten. Undo with `rustyard restore <app>`.\n\
                 case $- in *i*) ;; *) return ;; esac\n\
                 __rustyard_retired() { echo \"$1 has been replaced. Use $2 instead.\" >&2; return 127; }\n",
            );
            for t in takeovers {
                let value = match t.mode {
                    Mode::Redirect => sh_quote(&if cfg!(windows) {
                        t.program.replace('\\', "/")
                    } else {
                        t.program.clone()
                    }),
                    Mode::Retire => format!(
                        "__rustyard_retired {} {}",
                        sh_quote(&t.command),
                        sh_quote(&t.new_name())
                    ),
                };
                s.push_str(&format!("alias {}={}\n", t.command, sh_quote(&value)));
            }
        }
        Family::Fish => {
            s.push_str(
                "# Generated by Rustyard; changes are overwritten. Undo with `rustyard restore <app>`.\n\
                 status is-interactive; or return\n",
            );
            for t in takeovers {
                let body = match t.mode {
                    Mode::Redirect => format!("{} $argv", fish_quote(&t.program)),
                    Mode::Retire => format!("echo {} >&2; return 127", fish_quote(&retired(t))),
                };
                s.push_str(&format!("function {}; {body}; end\n", t.command));
            }
        }
        Family::PowerShell => {
            // The byte order mark makes Windows PowerShell read it as UTF-8.
            s.push_str(
                "\u{feff}# Generated by Rustyard; changes are overwritten. Undo with `rustyard restore <app>`.\n\
                 # Only for terminals people type in: scripts keep the original programs.\n\
                 $rustyardArgs = @([Environment]::GetCommandLineArgs() | Select-Object -Skip 1)\n\
                 if (-not ($rustyardArgs -match '^[-/]noe') -and \
                 ($rustyardArgs -match '^[-/](c|co.*|f|fi.*|e|ec|en.*|noni.*)$|\\.ps1$')) { return }\n",
            );
            for (i, t) in takeovers.iter().enumerate() {
                let target = match t.mode {
                    Mode::Redirect => ps_quote(&t.program),
                    Mode::Retire => {
                        s.push_str(&format!(
                            "function global:__rustyard_retired_{i} {{ Write-Host {} }}\n",
                            ps_quote(&retired(t))
                        ));
                        format!("'__rustyard_retired_{i}'")
                    }
                };
                // Names such as `ls` are built-in aliases that must keep
                // the AllScope option to be changed at all.
                s.push_str(&format!(
                    "Set-Alias -Name {} -Value {target} -Option AllScope -Scope Global -Force\n",
                    ps_quote(&t.command)
                ));
            }
        }
    }
    s
}

fn retired(t: &Takeover) -> String {
    format!("{} has been replaced. Use {} instead.", t.command, t.new_name())
}

#[cfg(test)]
mod profile_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn takeover(command: &str, mode: Mode) -> Takeover {
        Takeover {
            command: command.into(),
            mode,
            program: if cfg!(windows) {
                r"C:\it's here\eza.exe".into()
            } else {
                "/it's here/eza".into()
            },
        }
    }

    #[test]
    fn profile_keeps_everything_else_and_undo_is_exact() {
        let dir = crate::archive::tests::temp_dir("replace-profile");
        let paths = Paths::under(dir.join("data"));
        let file = dir.join("rc");
        let original = "export A=1\r\nalias ls='ls --color'\n";
        fs::write(&file, original).unwrap();
        let profiles = || {
            vec![Profile {
                family: Family::Sh,
                file: file.clone(),
            }]
        };
        let t = [takeover("ls", Mode::Redirect)];
        write(&paths, &t, &profiles()).unwrap();
        write(&paths, &t, &profiles()).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with(original));
        assert_eq!(text.matches(MARKER).count(), 1);
        assert!(generated(&paths, Family::Sh).exists());

        write(&paths, &[], &profiles()).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), original);
        assert!(!generated(&paths, Family::Sh).exists());
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_profile_rustyard_created_goes_away_again() {
        let dir = crate::archive::tests::temp_dir("replace-new");
        let file = dir.join("sub").join("profile.ps1");
        edit_profile(&file, Some(&load_line(Family::PowerShell, &dir.join("x.ps1")))).unwrap();
        assert!(file.exists());
        edit_profile(&file, None).unwrap();
        assert!(!file.exists());
        edit_profile(&file, None).unwrap();
        fs::remove_dir_all(dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_profile_keeps_its_link_when_emptied() {
        let dir = crate::archive::tests::temp_dir("replace-symlink");
        let dotfiles = dir.join("dotfiles");
        fs::create_dir_all(&dotfiles).unwrap();
        let target = dotfiles.join("zshrc");
        fs::write(&target, "").unwrap();
        let link = dir.join(".zshrc");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        edit_profile(&link, Some(&load_line(Family::Sh, &dir.join("x.sh")))).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap().matches(MARKER).count(), 1);
        edit_profile(&link, None).unwrap();

        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(&target).unwrap(), "");
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn direct_matches_win_over_partial_ones() {
        let (grep, git) = (["grep".to_string()], ["git".to_string()]);
        let all = [(Relation::Partial, &git[..]), (Relation::Direct, &grep[..])];
        assert_eq!(names(all.iter().copied()), ["grep"]);
        assert_eq!(names(all[..1].iter().copied()), ["git"]);
    }

    #[test]
    fn the_relation_is_that_of_the_names_taken_over() {
        let (menu, winget, grep) = ([], ["winget".to_string()], ["grep".to_string()]);
        // Found only in the app menu, so it has no name to take over.
        let all = [(Relation::Direct, &menu[..]), (Relation::Partial, &winget[..])];
        assert_eq!(relation(all.iter().copied()), Some(Relation::Partial));
        assert_eq!(names(all.iter().copied()), ["winget"]);

        let all = [(Relation::Partial, &winget[..]), (Relation::Direct, &grep[..])];
        assert_eq!(relation(all.iter().copied()), Some(Relation::Direct));
        assert_eq!(names(all.iter().copied()), ["grep"]);

        let all = [(Relation::Direct, &menu[..])];
        assert_eq!(relation(all.iter().copied()), None);
        assert!(names(all.iter().copied()).is_empty());
        assert_eq!(relation(all[..0].iter().copied()), None);
    }

    #[test]
    fn paths_are_quoted_as_data() {
        assert_eq!(sh_quote("a'b"), r"'a'\''b'");
        assert_eq!(ps_quote("a'b’c"), "'a''b’’c'");
        assert_eq!(fish_quote(r"a'\"), r"'a\'\\'");
    }

    #[cfg(windows)]
    #[test]
    fn powershell_opens_the_new_app_or_retires_the_name() {
        let dir = crate::archive::tests::temp_dir("replace it's");
        let program = dir.join("eza.cmd");
        fs::write(&program, "@echo NEW %1\r\n").unwrap();
        let t = [
            Takeover {
                command: "ls".into(),
                mode: Mode::Redirect,
                program: program.to_string_lossy().into_owned(),
            },
            takeover("cat", Mode::Retire),
        ];
        let file = dir.join("replace.ps1");
        fs::write(&file, script(Family::PowerShell, &t)).unwrap();
        let load = format!(". {}; ls hi; cat x", ps_quote(&file.to_string_lossy()));
        let run = |extra: &[&str]| {
            let out = std::process::Command::new("powershell")
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass"])
                .args(extra)
                .args(["-Command", &load])
                .stdin(std::process::Stdio::null())
                .env_remove("PSModulePath")
                .current_dir(&dir)
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let typed = run(&["-NoExit"]);
        assert!(typed.contains("NEW hi"), "{typed}");
        assert!(typed.contains("cat has been replaced. Use eza instead."), "{typed}");
        let scripted = run(&[]);
        assert!(!scripted.contains("NEW"), "{scripted}");
        fs::remove_dir_all(dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn bash_opens_the_new_app_or_retires_the_name() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::archive::tests::temp_dir("replace it's");
        let program = dir.join("eza");
        fs::write(&program, "#!/bin/sh\necho NEW $1\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let t = [
            Takeover {
                command: "ls".into(),
                mode: Mode::Redirect,
                program: program.to_string_lossy().into_owned(),
            },
            takeover("cat", Mode::Retire),
        ];
        let file = dir.join("replace.sh");
        fs::write(&file, script(Family::Sh, &t)).unwrap();
        let run = |flag: &str| {
            let out = std::process::Command::new("bash")
                .args(["--norc", "--noprofile", flag])
                .arg(format!(
                    "shopt -s expand_aliases\n. {}\nls hi\ncat x",
                    sh_quote(&file.to_string_lossy())
                ))
                .stdin(std::process::Stdio::null())
                .current_dir(&dir)
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
        };
        let typed = run("-ic");
        assert!(typed.contains("NEW hi"), "{typed}");
        assert!(typed.contains("cat has been replaced. Use eza instead."), "{typed}");
        assert!(!run("-c").contains("NEW"));
        fs::remove_dir_all(dir).ok();
    }
}
