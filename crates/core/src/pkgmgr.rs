//! Package managers Rustyard can delegate to when they are already
//! installed. Commands are fixed templates; the only variable part is the
//! package name, which is validated and passed as a single argument
//! without a shell.

use crate::platform::Os;
use crate::{Result, bail};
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
            Manager::Cargo => "Cargo (builds from source)",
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

    /// Installed package managers on this machine.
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

    fn args(self, op: Op, pkg: &str) -> Vec<String> {
        use Op::*;
        let a: &[&str] = match (self, op) {
            (Manager::Winget, Install) => &["install", "--exact", "--source", "winget", "--id"],
            (Manager::Winget, Upgrade) => &["upgrade", "--exact", "--source", "winget", "--id"],
            (Manager::Winget, Uninstall) => &["uninstall", "--exact", "--id"],
            (Manager::Scoop, Install) => &["install"],
            (Manager::Scoop, Upgrade) => &["update"],
            (Manager::Scoop, Uninstall) => &["uninstall"],
            (Manager::Homebrew, Install) => &["install"],
            (Manager::Homebrew, Upgrade) => &["upgrade"],
            (Manager::Homebrew, Uninstall) => &["uninstall"],
            (Manager::HomebrewCask, Install) => &["install", "--cask"],
            (Manager::HomebrewCask, Upgrade) => &["upgrade", "--cask"],
            (Manager::HomebrewCask, Uninstall) => &["uninstall", "--cask"],
            (Manager::Flatpak, Install) => &["install", "-y", "flathub"],
            (Manager::Flatpak, Upgrade) => &["update", "-y"],
            (Manager::Flatpak, Uninstall) => &["uninstall", "-y"],
            (Manager::Apt, Install) => &["install", "-y"],
            (Manager::Apt, Upgrade) => &["install", "--only-upgrade", "-y"],
            (Manager::Apt, Uninstall) => &["remove", "-y"],
            (Manager::Dnf, Install) => &["install", "-y"],
            (Manager::Dnf, Upgrade) => &["upgrade", "-y"],
            (Manager::Dnf, Uninstall) => &["remove", "-y"],
            // Without `-y`: refreshing the database alone would be a partial upgrade.
            (Manager::Pacman, Install | Upgrade) => &["-S", "--noconfirm"],
            (Manager::Pacman, Uninstall) => &["-R", "--noconfirm"],
            // Both install a newer version over an older one.
            (Manager::CargoBinstall, Install | Upgrade) => &["--no-confirm"],
            (Manager::Cargo, Install | Upgrade) => &["install", "--locked"],
            (Manager::CargoBinstall | Manager::Cargo, Uninstall) => &["uninstall"],
        };
        let mut v: Vec<String> = a.iter().map(|s| s.to_string()).collect();
        v.push(pkg.to_string());
        v
    }

    /// The exact command line, for display and execution.
    pub fn command(self, install: bool, pkg: &str) -> Result<CommandLine> {
        self.command_for(if install { Op::Install } else { Op::Uninstall }, pkg)
    }

    /// The command that brings `pkg` to the newest version this manager has.
    pub fn upgrade(self, pkg: &str) -> Result<CommandLine> {
        self.command_for(Op::Upgrade, pkg)
    }

    /// [`Manager::upgrade`] as the user would type it, without looking the
    /// program up.
    pub fn upgrade_text(self, pkg: &str) -> String {
        let mut words = Vec::new();
        if self.needs_pkexec() {
            words.push("sudo".to_string());
        }
        words.push(self.program().to_string());
        words.extend(self.args(Op::Upgrade, pkg));
        words.join(" ")
    }

    fn command_for(self, op: Op, pkg: &str) -> Result<CommandLine> {
        if !crate::manifest::is_valid_package(pkg) {
            bail!("invalid package name `{pkg}`");
        }
        // cargo-binstall installs are removed with `cargo uninstall`.
        let program = if op == Op::Uninstall && self == Manager::CargoBinstall {
            "cargo"
        } else {
            self.program()
        };
        let path = which(program).ok_or_else(|| crate::Error::new(format!("{} is not installed", self.label())))?;
        let mut args = self.args(op, pkg);
        if self.needs_pkexec() {
            args.insert(0, path.to_string_lossy().into_owned());
            let pkexec = which("pkexec").ok_or_else(|| crate::Error::new("pkexec is not installed"))?;
            return Ok(CommandLine { program: pkexec, args });
        }
        Ok(CommandLine { program: path, args })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Install,
    Upgrade,
    Uninstall,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLine {
    pub program: PathBuf,
    pub args: Vec<String>,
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

    /// Run to completion. `interactive`: share the terminal (CLI). Otherwise
    /// (GUI) Windows gets its own console window, so tools that ask
    /// questions, like WinGet's agreement prompt, can still be answered.
    pub fn run(&self, interactive: bool) -> Result<()> {
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.args);
        if !interactive {
            // The new console is also where its input and output go.
            #[cfg(not(windows))]
            cmd.stdin(std::process::Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
                cmd.creation_flags(CREATE_NEW_CONSOLE);
            }
        }
        let status = cmd.status()?;
        if !status.success() {
            bail!("`{}` failed ({status})", self.display());
        }
        Ok(())
    }
}

/// Find an executable on PATH, honouring PATHEXT on Windows.
pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".into())
            .split(';')
            .filter(|e| !e.is_empty())
            .map(|e| e.to_lowercase())
            .collect()
    } else {
        vec![String::new()]
    };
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

#[cfg(unix)]
fn is_executable(p: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(p: &std::path::Path) -> bool {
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
        let a = Manager::Winget.args(Op::Install, "Zed.Zed");
        assert_eq!(a.last().unwrap(), "Zed.Zed");
        assert!(Manager::Homebrew.command(true, "x; rm -rf /").is_err());
        assert!(Manager::Homebrew.command(true, "--force").is_err());
        assert!(Manager::Homebrew.upgrade("x; rm -rf /").is_err());
    }

    #[test]
    fn upgrade_commands_read_as_typed() {
        assert_eq!(
            Manager::HomebrewCask.upgrade_text("rustyard"),
            "brew upgrade --cask rustyard"
        );
        assert_eq!(
            Manager::Winget.upgrade_text("Rustyard.Rustyard"),
            "winget upgrade --exact --source winget --id Rustyard.Rustyard"
        );
        assert_eq!(
            Manager::Apt.upgrade_text("x"),
            "sudo apt-get install --only-upgrade -y x"
        );
    }
}
