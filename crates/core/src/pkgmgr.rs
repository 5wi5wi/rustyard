//! Package managers Rustyard can delegate to when they are already
//! installed. Commands are fixed templates; the only variable part is the
//! package name, which is validated and passed as a single argument
//! without a shell.

use crate::platform::Os;
use crate::{Result, bail};
use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Manager {
    Winget,
    Scoop,
    Homebrew,
    HomebrewCask,
    Flatpak,
    Apt,
    Dnf,
    Pacman,
    CargoBinstall,
    Cargo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    Install,
    Update,
    Remove,
}

impl Manager {
    pub const ALL: [Manager; 10] = [
        Manager::Winget,
        Manager::Scoop,
        Manager::Homebrew,
        Manager::HomebrewCask,
        Manager::Flatpak,
        Manager::Apt,
        Manager::Dnf,
        Manager::Pacman,
        Manager::CargoBinstall,
        Manager::Cargo,
    ];

    pub fn from_key(key: &str) -> Option<Manager> {
        Some(match key {
            "winget" => Manager::Winget,
            "scoop" => Manager::Scoop,
            "homebrew" | "brew" => Manager::Homebrew,
            "homebrew-cask" => Manager::HomebrewCask,
            "flatpak" => Manager::Flatpak,
            "apt" => Manager::Apt,
            "dnf" => Manager::Dnf,
            "pacman" => Manager::Pacman,
            "cargo-binstall" => Manager::CargoBinstall,
            "cargo" => Manager::Cargo,
            _ => return None,
        })
    }

    pub fn key(self) -> &'static str {
        match self {
            Manager::Winget => "winget",
            Manager::Scoop => "scoop",
            Manager::Homebrew => "homebrew",
            Manager::HomebrewCask => "homebrew-cask",
            Manager::Flatpak => "flatpak",
            Manager::Apt => "apt",
            Manager::Dnf => "dnf",
            Manager::Pacman => "pacman",
            Manager::CargoBinstall => "cargo-binstall",
            Manager::Cargo => "cargo",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Manager::Winget => "WinGet",
            Manager::Scoop => "Scoop",
            Manager::Homebrew | Manager::HomebrewCask => "Homebrew",
            Manager::Flatpak => "Flatpak",
            Manager::Apt => "APT",
            Manager::Dnf => "DNF",
            Manager::Pacman => "pacman",
            Manager::CargoBinstall => "cargo-binstall",
            Manager::Cargo => "Cargo",
        }
    }

    fn program(self) -> &'static str {
        match self {
            Manager::Winget => "winget",
            Manager::Scoop => "scoop",
            Manager::Homebrew | Manager::HomebrewCask => "brew",
            Manager::Flatpak => "flatpak",
            Manager::Apt => "apt-get",
            Manager::Dnf => "dnf",
            Manager::Pacman => "pacman",
            Manager::CargoBinstall => "cargo-binstall",
            Manager::Cargo => "cargo",
        }
    }

    pub fn available_on(self, os: Os) -> bool {
        match self {
            Manager::Winget | Manager::Scoop => os == Os::Windows,
            Manager::HomebrewCask => os == Os::Macos,
            Manager::Homebrew => os != Os::Windows,
            Manager::Flatpak | Manager::Apt | Manager::Dnf | Manager::Pacman => os == Os::Linux,
            Manager::CargoBinstall | Manager::Cargo => true,
        }
    }

    /// Order in which managers are tried on `os` when no direct download fits.
    /// Building from source with Cargo is always the last resort.
    pub fn preference(os: Os) -> &'static [Manager] {
        match os {
            Os::Windows => &[Manager::Winget, Manager::Scoop, Manager::CargoBinstall, Manager::Cargo],
            Os::Macos => &[
                Manager::Homebrew,
                Manager::HomebrewCask,
                Manager::CargoBinstall,
                Manager::Cargo,
            ],
            Os::Linux => &[
                Manager::Flatpak,
                Manager::Apt,
                Manager::Dnf,
                Manager::Pacman,
                Manager::Homebrew,
                Manager::CargoBinstall,
                Manager::Cargo,
            ],
        }
    }

    /// The manager whose packages this one installs under the same names.
    pub fn same_packages_as(self) -> Option<Manager> {
        (self == Manager::CargoBinstall).then_some(Manager::Cargo)
    }

    /// Both kinds of Homebrew package come from the one `brew` the user has.
    pub fn same_tool(self, other: Manager) -> bool {
        self.program() == other.program()
    }

    /// `managers` as the user knows them: each program once.
    pub fn tools(managers: &[Manager]) -> Vec<Manager> {
        let mut out: Vec<Manager> = Vec::new();
        for m in managers {
            if !out.iter().any(|o| o.same_tool(*m)) {
                out.push(*m);
            }
        }
        out
    }

    pub fn detect(os: Os) -> Vec<Manager> {
        Manager::ALL
            .into_iter()
            .filter(|m| m.available_on(os) && which(m.program()).is_some())
            .filter(|m| !m.needs_pkexec() || which("pkexec").is_some())
            .collect()
    }

    /// System package managers need root; Rustyard asks through polkit's
    /// `pkexec`, which shows the desktop's own authentication dialog.
    pub fn needs_pkexec(self) -> bool {
        matches!(self, Manager::Apt | Manager::Dnf | Manager::Pacman)
    }

    /// Whether the manager on this computer knows the package, as far as it
    /// can tell without the network. Distributions carry different packages,
    /// and Flatpak only reaches Flathub when it has been set up.
    pub fn offers(self, pkg: &str) -> bool {
        match self {
            Manager::Apt => query("apt-cache", &["show", pkg]).is_some(),
            Manager::Pacman => query("pacman", &["-Si", pkg]).is_some(),
            Manager::Flatpak => query("flatpak", &["remotes", "--columns=name"])
                .is_some_and(|remotes| remotes.lines().any(|l| l.trim() == "flathub")),
            _ => true,
        }
    }

    /// Whether the package is already on this computer. Installing it again
    /// could upgrade something the user set up without Rustyard, and
    /// uninstalling it later would remove it.
    pub fn has_installed(self, pkg: &str) -> bool {
        match self {
            Manager::Winget => query("winget", &["list", "--exact", "--source", "winget", "--id", pkg]).is_some(),
            Manager::Scoop => std::env::var_os("SCOOP")
                .map(PathBuf::from)
                .or_else(|| Some(dirs::home_dir()?.join("scoop")))
                .is_some_and(|s| s.join("apps").join(pkg).exists()),
            Manager::Homebrew => query("brew", &["list", "--formula", pkg]).is_some(),
            Manager::HomebrewCask => query("brew", &["list", "--cask", pkg]).is_some(),
            Manager::Flatpak => query("flatpak", &["info", pkg]).is_some(),
            Manager::Apt => query("dpkg-query", &["-W", "-f=${Status}", pkg])
                .is_some_and(|status| status.ends_with(" ok installed")),
            Manager::Dnf => query("rpm", &["-q", pkg]).is_some(),
            Manager::Pacman => query("pacman", &["-Q", pkg]).is_some(),
            Manager::CargoBinstall | Manager::Cargo => query("cargo", &["install", "--list"])
                .is_some_and(|list| list.lines().any(|l| l.split(" v").next() == Some(pkg))),
        }
    }

    /// Those of `pkgs` that are already on this computer. Asks once for them
    /// all: [`Manager::has_installed`] can take a second for each.
    pub fn installed_of<'a>(self, pkgs: &[&'a str]) -> Vec<&'a str> {
        let (program, args): (&str, &[&str]) = match self {
            // Reads the disk only.
            Manager::Scoop => return pkgs.iter().copied().filter(|p| self.has_installed(p)).collect(),
            Manager::Winget => ("winget", &["list", "--source", "winget", "--disable-interactivity"]),
            Manager::Homebrew => ("brew", &["list", "--formula", "--full-name"]),
            Manager::HomebrewCask => ("brew", &["list", "--cask", "--full-name"]),
            Manager::Flatpak => ("flatpak", &["list", "--app", "--columns=application"]),
            Manager::Apt => ("dpkg-query", &["-W", "-f=${Package} ${Status}\n"]),
            Manager::Dnf => ("rpm", &["-qa", "--qf", "%{NAME}\n"]),
            Manager::Pacman => ("pacman", &["-Qq"]),
            Manager::CargoBinstall | Manager::Cargo => ("cargo", &["install", "--list"]),
        };
        let out = query(program, args).unwrap_or_default();
        self.listed(&out, pkgs, |p| self.has_installed(p))
    }

    /// Those of `pkgs` in the list `out`, where `confirm` asks for one alone.
    fn listed<'a>(self, out: &str, pkgs: &[&'a str], confirm: impl Fn(&str) -> bool) -> Vec<&'a str> {
        let have = self.parse_list(out);
        // WinGet can cut a long id to fit its table. The mark it ends with is
        // not always readable in the console's encoding.
        let cut: Vec<&str> = have
            .iter()
            .filter(|_| self == Manager::Winget)
            .filter_map(|w| w.strip_suffix(['\u{2026}', '\u{fffd}']))
            .filter(|start| !start.is_empty())
            .collect();
        pkgs.iter()
            .copied()
            .filter(|p| have.contains(p) || (cut.iter().any(|start| p.starts_with(start)) && confirm(p)))
            .collect()
    }

    fn parse_list(self, out: &str) -> HashSet<&str> {
        match self {
            // A table: Name, Id, Version, ... The name can have spaces; the
            // id is a word of its own.
            Manager::Winget => out.split_whitespace().collect(),
            // A removed package can stay listed for its settings.
            Manager::Apt => out
                .lines()
                .filter(|l| l.ends_with(" ok installed"))
                .filter_map(|l| l.split(' ').next())
                .collect(),
            // `tool v1.0.0 (C:\src\tool):` was built from a folder or a
            // repository. An update would put the published crate over it.
            Manager::CargoBinstall | Manager::Cargo => out
                .lines()
                .filter(|l| !l.contains('('))
                .filter_map(|l| Some(l.split_once(" v")?.0))
                .collect(),
            _ => out.lines().map(str::trim).collect(),
        }
    }

    fn args(self, task: Task, pkg: &str) -> Vec<String> {
        use Task::*;
        let a: &[&str] = match (self, task) {
            (Manager::Winget, Install) => &["install", "--exact", "--source", "winget", "--id"],
            (Manager::Winget, Update) => &["upgrade", "--exact", "--source", "winget", "--id"],
            (Manager::Winget, Remove) => &["uninstall", "--exact", "--id"],
            (Manager::Scoop, Install) => &["install"],
            (Manager::Scoop, Update) => &["update"],
            (Manager::Scoop, Remove) => &["uninstall"],
            (Manager::Homebrew, Install) => &["install"],
            (Manager::Homebrew, Update) => &["upgrade"],
            (Manager::Homebrew, Remove) => &["uninstall"],
            (Manager::HomebrewCask, Install) => &["install", "--cask"],
            (Manager::HomebrewCask, Update) => &["upgrade", "--cask"],
            (Manager::HomebrewCask, Remove) => &["uninstall", "--cask"],
            (Manager::Flatpak, Install) => &["install", "-y", "flathub"],
            (Manager::Flatpak, Update) => &["update", "-y"],
            (Manager::Flatpak, Remove) => &["uninstall", "-y"],
            (Manager::Apt, Install) => &["install", "-y"],
            (Manager::Apt, Update) => &["install", "-y", "--only-upgrade"],
            (Manager::Apt, Remove) => &["remove", "-y"],
            (Manager::Dnf, Install) => &["install", "-y"],
            (Manager::Dnf, Update) => &["upgrade", "-y"],
            (Manager::Dnf, Remove) => &["remove", "-y"],
            // Without `-y`: refreshing the database alone would be a partial upgrade.
            (Manager::Pacman, Install | Update) => &["-S", "--noconfirm", "--needed"],
            (Manager::Pacman, Remove) => &["-R", "--noconfirm"],
            // Both build or fetch only what is newer than the installed one.
            // cargo-binstall would otherwise compile from source when it finds
            // no prebuilt file; that is Cargo's route, which says so.
            (Manager::CargoBinstall, Install | Update) => &["--no-confirm", "--disable-strategies", "compile"],
            (Manager::Cargo, Install | Update) => &["install", "--locked"],
            (Manager::CargoBinstall | Manager::Cargo, Remove) => &["uninstall"],
        };
        let mut v: Vec<String> = a.iter().map(|s| s.to_string()).collect();
        v.push(pkg.to_string());
        v
    }

    /// The command for `task` as the user would type it, without looking the
    /// program up.
    pub fn command_text(self, task: Task, pkg: &str) -> String {
        let mut words = Vec::new();
        if self.needs_pkexec() {
            words.push("sudo".to_string());
        }
        words.push(self.program().to_string());
        words.extend(self.args(task, pkg));
        words.join(" ")
    }

    pub fn command(self, task: Task, pkg: &str) -> Result<CommandLine> {
        if !crate::manifest::is_valid_package(pkg) {
            bail!("invalid package name `{pkg}`");
        }
        // cargo-binstall installs are removed with `cargo uninstall`.
        let program = if task == Task::Remove && self == Manager::CargoBinstall {
            "cargo"
        } else {
            self.program()
        };
        let path = which(program).ok_or_else(|| crate::Error::new(format!("{} is not installed", self.label())))?;
        let mut args = self.args(task, pkg);
        if self.needs_pkexec() {
            args.insert(0, path.to_string_lossy().into_owned());
            let pkexec = which("pkexec").ok_or_else(|| crate::Error::new("pkexec is not installed"))?;
            return Ok(CommandLine {
                program: pkexec,
                args,
                env: Vec::new(),
            });
        }
        Ok(CommandLine {
            program: path,
            args,
            env: Vec::new(),
        })
    }
}

impl Manager {
    /// An error if removing `pkg` would also remove packages that need it, or
    /// if the manager cannot say. APT and DNF remove those without asking when
    /// told `-y`; the other managers refuse by themselves or have none.
    pub fn check_removal(self, pkg: &str) -> Result<()> {
        let (program, args): (_, &[&str]) = match self {
            Manager::Apt => ("apt-get", &["-s", "remove", "-y", pkg]),
            // `dnf remove --assumeno` needs root on some systems; this does not.
            Manager::Dnf => ("rpm", &["-e", "--test", pkg]),
            _ => return Ok(()),
        };
        let label = self.label();
        let by_hand = format!("`sudo {} remove {pkg}`", self.program());
        let others = ask(program, args)
            .and_then(|answer| self.parse_also_removed(pkg, &answer))
            .ok_or_else(|| {
                crate::Error::new(format!(
                    "Rustyard could not check what {label} would remove along with `{pkg}`. Nothing was removed. \
                     To see it and decide yourself, run {by_hand} in a terminal."
                ))
            })?;
        if others.is_empty() {
            return Ok(());
        }
        bail!(
            "{label} would also remove packages that need `{pkg}`: {}. Nothing was removed. \
             To remove them all, run {by_hand} in a terminal.",
            others.join(", ")
        );
    }

    /// The packages that would go along with `pkg`, or `None` if the answer
    /// does not say.
    fn parse_also_removed(self, pkg: &str, answer: &Answer) -> Option<Vec<String>> {
        let mut others: Vec<String> = match self {
            Manager::Apt if answer.success => answer
                .stdout
                .lines()
                .filter_map(|l| l.strip_prefix("Remv ").or_else(|| l.strip_prefix("Purg ")))
                .filter_map(|l| l.split_whitespace().next())
                .filter(|name| name.split(':').next() != Some(pkg))
                .map(str::to_string)
                .collect(),
            Manager::Dnf if answer.success => Vec::new(),
            Manager::Dnf => {
                let gone = format!("package {pkg} is not installed");
                if answer.stderr.lines().any(|l| l.ends_with(&gone)) {
                    return Some(Vec::new());
                }
                let needed_by: Vec<String> = answer
                    .stderr
                    .lines()
                    .filter_map(|l| l.split_once(" is needed by (installed) "))
                    .filter_map(|(_, package)| package.trim().rsplitn(3, '-').last())
                    .map(str::to_string)
                    .collect();
                if needed_by.is_empty() {
                    return None;
                }
                needed_by
            }
            _ => return None,
        };
        others.sort();
        others.dedup();
        Some(others)
    }

    /// The version still installed after `pkg` was removed. Homebrew removes
    /// only the newest one when it was told to keep old versions.
    pub fn version_left_behind(self, pkg: &str) -> Option<String> {
        (self == Manager::Homebrew).then(|| self.installed_version(pkg))?
    }

    /// The version of `pkg` this manager has installed, as the project
    /// numbers it. `None` when it cannot tell.
    pub fn installed_version(self, pkg: &str) -> Option<String> {
        if !crate::manifest::is_valid_package(pkg) {
            return None;
        }
        let (program, args): (&str, &[&str]) = match self {
            Manager::Homebrew => ("brew", &["list", "--versions", pkg]),
            Manager::HomebrewCask => ("brew", &["list", "--cask", "--versions", pkg]),
            Manager::Winget => (
                "winget",
                &[
                    "list",
                    "--accept-source-agreements",
                    "--disable-interactivity",
                    "--exact",
                    "--id",
                    pkg,
                ],
            ),
            Manager::Scoop => ("scoop", &["list", pkg]),
            Manager::Flatpak => ("flatpak", &["info", pkg]),
            Manager::Apt => ("dpkg-query", &["-W", "-f=${Version}", pkg]),
            Manager::Dnf => ("rpm", &["-q", "--qf", "%{VERSION}", pkg]),
            Manager::Pacman => ("pacman", &["-Q", pkg]),
            Manager::Cargo | Manager::CargoBinstall => ("cargo", &["install", "--list"]),
        };
        let mut cmd = Command::new(which(program)?);
        cmd.args(args);
        cmd.env("LC_ALL", "C").stdin(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(crate::platform::CREATE_NO_WINDOW);
        }
        let out = cmd.output().ok().filter(|o| o.status.success())?;
        self.parse_installed(pkg, &String::from_utf8_lossy(&out.stdout))
    }

    fn parse_installed(self, pkg: &str, out: &str) -> Option<String> {
        // `tap/name` and `bucket/name` are listed by the name alone.
        let name = pkg.rsplit('/').next().unwrap_or(pkg);
        fn after<'a>(line: &'a str, name: &str) -> Option<std::str::SplitWhitespace<'a>> {
            let mut words = line.split_whitespace();
            words
                .next()
                .is_some_and(|w| w.eq_ignore_ascii_case(name))
                .then_some(words)
        }
        let row = |line| after(line, name);
        let raw = match self {
            // Several kegs can be installed; the last is the newest.
            Manager::Homebrew | Manager::HomebrewCask => out.lines().find_map(row)?.last()?,
            Manager::Scoop | Manager::Pacman => out.lines().find_map(row)?.next()?,
            // A table: Name, Id, Version, ... The name can have spaces; the
            // id cannot, and the version follows it.
            Manager::Winget => out.lines().find_map(|l| {
                let mut words = l.split_whitespace().skip_while(|w| !w.eq_ignore_ascii_case(pkg));
                words.next().and(words.next())
            })?,
            Manager::Flatpak => out.lines().find_map(|l| l.trim().strip_prefix("Version:"))?,
            Manager::Apt | Manager::Dnf => out,
            // `ripgrep v14.1.1:` or `tool v1.0.0 (https://…):`
            Manager::Cargo | Manager::CargoBinstall => out.lines().find_map(|l| row(l)?.next())?.trim_end_matches(':'),
        };
        let v = upstream(self, raw.trim());
        (!v.is_empty() && v.contains(|c: char| c.is_ascii_digit())).then(|| v.to_string())
    }
}

/// A packaged version without what the packaging adds: an epoch (`1:`), a
/// Debian or Arch revision (`-1ubuntu2`), a Homebrew revision (`_1`) or a
/// cask's build after the comma. Left on, these read as pre-releases.
fn upstream(manager: Manager, v: &str) -> &str {
    let v = match v.split_once(':') {
        Some((epoch, rest)) if !epoch.is_empty() && epoch.bytes().all(|b| b.is_ascii_digit()) => rest,
        _ => v,
    };
    match manager {
        Manager::Apt | Manager::Pacman => v.rsplit_once('-').map_or(v, |(up, _)| up),
        Manager::Homebrew => match v.rsplit_once('_') {
            Some((up, rev)) if !rev.is_empty() && rev.bytes().all(|b| b.is_ascii_digit()) => up,
            _ => v,
        },
        Manager::HomebrewCask => v.split(',').next().unwrap_or(v),
        _ => v,
    }
}

/// Where a command Rustyard runs reads its input and writes its output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Streams {
    /// Rustyard's own, such as the terminal it runs in.
    Inherit,
    /// No input, and output on Rustyard's stderr, so that its stdout carries
    /// only what Rustyard writes there, like `rustyard mcp`'s messages.
    Stderr,
    /// A console window of its own, where tools that ask questions, like
    /// WinGet's agreement prompt, can still be answered. It inherits
    /// Rustyard's stdout all the same: `rustyard mcp` must not run WinGet or
    /// Scoop.
    #[cfg(windows)]
    NewConsole,
}

impl Streams {
    /// For a command run without a terminal to share (GUI, `rustyard mcp`).
    #[cfg(windows)]
    pub const DETACHED: Streams = Streams::NewConsole;
    #[cfg(not(windows))]
    pub const DETACHED: Streams = Streams::Stderr;

    pub(crate) fn apply(self, cmd: &mut Command) -> &mut Command {
        match self {
            Streams::Inherit => cmd,
            Streams::Stderr => cmd.stdin(std::process::Stdio::null()).stdout(std::io::stderr()),
            #[cfg(windows)]
            Streams::NewConsole => {
                use std::os::windows::process::CommandExt;
                const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
                cmd.creation_flags(CREATE_NEW_CONSOLE)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLine {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl CommandLine {
    pub fn display(&self) -> String {
        let prog = self
            .program
            .file_name()
            .map(|f| f.to_string_lossy())
            .unwrap_or_default();
        std::iter::once(prog.into_owned())
            .chain(self.args.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Run to completion, in the terminal when `interactive` (CLI), otherwise
    /// with [`Streams::DETACHED`].
    pub fn run(&self, interactive: bool) -> Result<()> {
        let streams = if interactive {
            Streams::Inherit
        } else {
            Streams::DETACHED
        };
        let status = streams
            .apply(
                Command::new(&self.program)
                    .args(&self.args)
                    .envs(self.env.iter().cloned()),
            )
            .status()?;
        if !status.success() && !nothing_newer(&self.args, status.code()) {
            bail!("`{}` failed ({status})", self.display());
        }
        Ok(())
    }
}

/// `winget upgrade` reports "no newer version" as a failure (0x8A15002B).
pub(crate) fn nothing_newer(args: &[String], code: Option<i32>) -> bool {
    args.first().is_some_and(|a| a == "upgrade") && code == Some(0x8A15_002B_u32 as i32)
}

/// Ask a manager something. Its answer, or `None` if that is no, an error, or
/// the program is missing. Changes nothing and shows no window.
fn query(program: &str, args: &[&str]) -> Option<String> {
    let out = quiet(program, args)?
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// What a manager said, in English, whether or not it succeeded.
struct Answer {
    success: bool,
    stdout: String,
    stderr: String,
}

/// Like [`query`], for a question whose "no" explains itself.
fn ask(program: &str, args: &[&str]) -> Option<Answer> {
    let out = quiet(program, args)?.env("LC_ALL", "C").output().ok()?;
    Some(Answer {
        success: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

fn quiet(program: &str, args: &[&str]) -> Option<Command> {
    let mut cmd = Command::new(which(program)?);
    cmd.args(args).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::platform::CREATE_NO_WINDOW);
    }
    Some(cmd)
}

/// Find an executable on PATH, honouring PATHEXT on Windows.
pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts = extensions();
    for dir in std::env::split_paths(&path) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for ext in &exts {
            let candidate = dir.join(format!("{name}{ext}"));
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// What a command's file name may end in, in order of preference.
pub(crate) fn extensions() -> Vec<String> {
    if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".into())
            .split(';')
            .filter(|e| !e.is_empty())
            .map(|e| e.to_lowercase())
            .collect()
    } else {
        vec![String::new()]
    }
}

#[cfg(unix)]
pub(crate) fn is_executable(p: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
pub(crate) fn is_executable(p: &std::path::Path) -> bool {
    p.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip() {
        for m in Manager::ALL {
            assert_eq!(Manager::from_key(m.key()), Some(m));
        }
    }

    #[test]
    fn package_is_one_argument() {
        for m in Manager::ALL {
            for task in [Task::Install, Task::Update, Task::Remove] {
                assert_eq!(m.args(task, "Zed.Zed").last().unwrap(), "Zed.Zed");
                for bad in ["x; rm -rf /", "--force", ""] {
                    let e = m.command(task, bad).unwrap_err();
                    assert!(e.0.contains("invalid package name"), "{e}");
                }
            }
        }
    }

    #[test]
    fn reads_what_a_removal_takes_along() {
        let read = |m: Manager, pkg: &str, success: bool, stdout: &str, stderr: &str| {
            let answer = Answer {
                success,
                stdout: stdout.into(),
                stderr: stderr.into(),
            };
            m.parse_also_removed(pkg, &answer)
        };
        let names = |list: &[&str]| Some(list.iter().map(|s| s.to_string()).collect::<Vec<_>>());

        let apt = |pkg, out| read(Manager::Apt, pkg, true, out, "");
        let git = "The following packages were automatically installed and are no longer required:\n  git-man less\n\
                   The following packages will be REMOVED:\n  git git-lfs\n\
                   0 upgraded, 0 newly installed, 2 to remove and 0 not upgraded.\n\
                   Remv git-lfs [3.6.1-1+deb13u1]\nRemv git [1:2.47.3-0+deb13u1]\n";
        assert_eq!(apt("git", git), names(&["git-lfs"]));
        assert_eq!(apt("ripgrep", "Remv ripgrep [14.1.1-1+b4]\n"), names(&[]));
        assert_eq!(apt("steam", "Purg steam:i386 [1.0]\n"), names(&[]));
        assert_eq!(
            apt("fzf", "Package 'fzf' is not installed, so not removed\n"),
            names(&[])
        );
        let unknown = "E: Unable to locate package tool\n";
        assert_eq!(read(Manager::Apt, "tool", false, "", unknown), None);

        let dnf = |pkg, err| read(Manager::Dnf, pkg, false, "", err);
        assert_eq!(read(Manager::Dnf, "tree", true, "", ""), names(&[]));
        let core = "error: Failed dependencies:\n\
                    \tgit-core = 2.56.1-1.fc45 is needed by (installed) git-core-doc-2.56.1-1.fc45.noarch\n\
                    \tgit-core = 2.56.1-1.fc45 is needed by (installed) git-2.56.1-1.fc45.aarch64\n\
                    \tgit-core >= 1.8.5 is needed by (installed) git-lfs-3.7.1-6.fc45.aarch64\n\
                    \tgit-core is needed by (installed) git-lfs-3.7.1-6.fc45.aarch64\n";
        assert_eq!(dnf("git-core", core), names(&["git", "git-core-doc", "git-lfs"]));
        assert_eq!(dnf("tool", "error: package tool is not installed\n"), names(&[]));
        assert_eq!(dnf("tool", "error: cannot open Packages database\n"), None);
    }

    #[test]
    fn reads_installed_versions() {
        use Manager::*;
        let read = |m: Manager, pkg: &str, out: &str| m.parse_installed(pkg, out);
        assert_eq!(
            read(Homebrew, "ripgrep", "ripgrep 14.1.0 14.1.1_1\n").as_deref(),
            Some("14.1.1")
        );
        assert_eq!(read(Homebrew, "someone/tap/tool", "tool 2.0\n").as_deref(), Some("2.0"));
        assert_eq!(
            read(HomebrewCask, "zed", "zed 0.170.4,abc123\n").as_deref(),
            Some("0.170.4")
        );
        assert_eq!(read(Apt, "fish", "1:3.7.1-1ubuntu2").as_deref(), Some("3.7.1"));
        assert_eq!(read(Dnf, "fish", "3.7.1").as_deref(), Some("3.7.1"));
        assert_eq!(read(Pacman, "helix", "helix 25.01.1-2\n").as_deref(), Some("25.01.1"));
        assert_eq!(
            read(
                Flatpak,
                "org.x.Y",
                "\nY - thing\n\n          ID: org.x.Y\n     Version: 1.4.0\n"
            )
            .as_deref(),
            Some("1.4.0")
        );
        let winget = "Name          Id          Version Source\n----------------------------------\nZed Editor    Zed.Zed     0.170.4 winget\n";
        assert_eq!(read(Winget, "Zed.Zed", winget).as_deref(), Some("0.170.4"));
        let scoop = "Installed apps matching 'bat':\n\nName Version Source Updated\n---- ------- ------ -------\nbat  0.24.0  main   2026-01-01\n";
        assert_eq!(read(Scoop, "main/bat", scoop).as_deref(), Some("0.24.0"));
        let cargo =
            "bat v0.24.0:\n    bat\nrustyard v0.5.0 (https://github.com/rustyardorg/rustyard#abc):\n    rustyard\n";
        assert_eq!(read(Cargo, "rustyard", cargo).as_deref(), Some("v0.5.0"));
        assert_eq!(read(Cargo, "ripgrep", cargo), None);
        assert_eq!(read(Homebrew, "ripgrep", "Error: No such keg"), None);
    }

    #[test]
    fn reads_what_is_installed() {
        use Manager::*;
        let has = |m: Manager, pkg: &str, out: &str| m.parse_list(out).contains(pkg);
        let winget = "Name          Id          Version Source\n----------------------------------\nZed Editor    Zed.Zed     0.170.4 winget\n";
        assert!(has(Winget, "Zed.Zed", winget));
        assert!(!has(Winget, "Zed.Zed.Preview", winget) && !has(Winget, "Zed.Ze", winget));
        let cargo = "bat v0.24.0:\n    bat\n    batcat\nmine v0.5.0 (C:\\src\\mine):\n    mine\n";
        assert!(has(Cargo, "bat", cargo));
        assert!(!has(Cargo, "batcat", cargo), "a program, not a crate");
        assert!(!has(Cargo, "mine", cargo), "built from a folder");
        let apt = "fish install ok installed\nbat deinstall ok config-files\n";
        assert!(has(Apt, "fish", apt) && !has(Apt, "bat", apt));
        let brew = "ripgrep\nsomeone/tap/tool\n";
        assert!(has(Homebrew, "someone/tap/tool", brew) && !has(Homebrew, "tool", brew));
    }

    #[test]
    fn an_id_winget_cut_off_is_asked_for_by_itself() {
        let asked = std::cell::RefCell::new(Vec::new());
        let confirm = |p: &str| {
            asked.borrow_mut().push(p.to_string());
            p == "BurntSushi.ripgrep.MSVC"
        };
        let out = "Name     Id                 Version Source\n\
                   ------------------------------------------\n\
                   RipGrep\u{2026} BurntSushi.ripgre\u{2026} 15.1.0  winget\n\
                   \u{2026}        Zed.Zed            0.170.4 winget\n";
        let pkgs = [
            "BurntSushi.ripgrep.MSVC",
            "BurntSushi.ripgrep.GNU",
            "Zed.Zed",
            "astral-sh.uv",
        ];
        assert_eq!(
            Manager::Winget.listed(out, &pkgs, confirm),
            ["BurntSushi.ripgrep.MSVC", "Zed.Zed"]
        );
        assert_eq!(*asked.borrow(), ["BurntSushi.ripgrep.MSVC", "BurntSushi.ripgrep.GNU"]);
    }

    #[test]
    fn update_commands_read_as_typed() {
        let update = |m: Manager, pkg| m.command_text(Task::Update, pkg);
        assert_eq!(
            update(Manager::HomebrewCask, "rustyard"),
            "brew upgrade --cask rustyard"
        );
        assert_eq!(
            update(Manager::Winget, "Rustyard.Rustyard"),
            "winget upgrade --exact --source winget --id Rustyard.Rustyard"
        );
        assert_eq!(update(Manager::Apt, "x"), "sudo apt-get install -y --only-upgrade x");
    }

    #[test]
    fn binstall_never_builds_from_source() {
        for task in [Task::Install, Task::Update] {
            assert_eq!(
                Manager::CargoBinstall.command_text(task, "ripgrep"),
                "cargo-binstall --no-confirm --disable-strategies compile ripgrep"
            );
        }
        assert_eq!(
            Manager::Cargo.command_text(Task::Install, "ripgrep"),
            "cargo install --locked ripgrep"
        );
    }

    #[test]
    fn homebrew_is_one_choice() {
        use Manager::*;
        assert_eq!(Manager::tools(&[Homebrew, HomebrewCask, Cargo]), [Homebrew, Cargo]);
    }

    #[test]
    fn no_newer_version_is_not_a_failure() {
        let args = |task| Manager::Winget.args(task, "Zed.Zed");
        assert!(nothing_newer(&args(Task::Update), Some(-1978335189)));
        assert!(!nothing_newer(&args(Task::Install), Some(-1978335189)));
        assert!(!nothing_newer(&args(Task::Update), Some(1)));
    }
}
