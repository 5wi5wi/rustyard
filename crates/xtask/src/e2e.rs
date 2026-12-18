use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

type Result<T = ()> = std::result::Result<T, String>;

const OS: &str = if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(windows) {
    "windows"
} else {
    "linux"
};
const EXE: &str = std::env::consts::EXE_SUFFIX;

pub fn run(rustyard: &Path) -> Result {
    let dirs = Dirs::find()?;
    let ry = |args: &[&str]| {
        let mut command = Command::new(rustyard);
        command.args(args);
        command
    };

    step("search");
    status(&mut ry(&["sync"]))?;
    check(
        stdout(&mut ry(&["search", "grep"]))?.contains("ripgrep"),
        "search does not find ripgrep",
    )?;

    step("archive with one program");
    status(&mut ry(&["install", "ripgrep", "--yes"]))?;
    let rg = dirs.bin.join(format!("rg{EXE}"));
    check(
        stdout(Command::new(&rg).arg("--version"))?.contains("ripgrep"),
        "rg does not run",
    )?;
    check(stdout(&mut ry(&["list"]))?.contains("ripgrep"), "ripgrep is not listed")?;

    step("update");
    let receipt = dirs.data.join("receipts").join("ripgrep.toml");
    write(&receipt, &with_version(&read(&receipt)?, "0.0.1"))?;
    status(&mut ry(&["update", "ripgrep", "--yes"]))?;
    check(
        stdout(Command::new(&rg).arg("--version"))?.contains("ripgrep"),
        "rg does not run after the update",
    )?;
    check(
        !read(&receipt)?.contains("\"0.0.1\""),
        "the update did not change the version",
    )?;

    step("program that needs the files next to it");
    status(&mut ry(&["install", "helix", "--yes"]))?;
    let hx = dirs.bin.join(if OS == "windows" { "hx.cmd" } else { "hx" });
    check(
        contains_ci(&stdout(Command::new(&hx).arg("--version"))?, "helix"),
        "hx does not run",
    )?;
    let health = stdout(Command::new(&hx).args(["--health", "rust"]))?;
    check(
        health
            .lines()
            .any(|line| contains_ci(line, "highlight") && line.contains('✓')),
        "hx does not find its runtime files",
    )?;

    step("windowed app");
    let gui = if OS == "windows" { "alacritty" } else { "sniffnet" };
    status(&mut ry(&["install", gui, "--yes"]))?;
    let desktop_entry = dirs.menu.join("rustyard-sniffnet.desktop");
    match OS {
        "windows" => check(dirs.menu.join("Alacritty.lnk").is_file(), "no Start menu entry")?,
        "macos" => {
            check(
                is_executable(&dirs.apps.join("Sniffnet.app/Contents/MacOS/sniffnet")),
                "Sniffnet.app is missing",
            )?;
            let mounted = Command::new("hdiutil").arg("info").output().is_ok_and(|info| {
                info.status.success() && contains_ci(&String::from_utf8_lossy(&info.stdout), "sniffnet")
            });
            check(!mounted, "the disk image is still mounted")?;
        }
        _ => {
            check(desktop_entry.is_file(), "no launcher")?;
            let valid = Command::new("desktop-file-validate").arg(&desktop_entry).status();
            check(valid.is_ok_and(|s| s.success()), "the launcher is not valid")?;
            let program = read(&desktop_entry)?
                .lines()
                .find_map(|line| line.strip_prefix("Exec=\"")?.strip_suffix('"').map(PathBuf::from));
            check(
                program.is_some_and(|p| is_executable(&p)),
                "the launcher does not point to a program",
            )?;
        }
    }

    if in_ci() && OS != "windows" {
        step("replace and restore");
        let shell = if OS == "macos" { "zsh" } else { "bash" };
        let home = home()?;
        touch(&home.join(format!(".{shell}rc")))?;
        let shell_path = find_in_path(shell).ok_or_else(|| format!("{shell} is not on PATH"))?;
        status(ry(&["replace", "ripgrep", "--yes"]).env("SHELL", &shell_path))?;
        check(grep_opens_ripgrep(shell), "grep does not open ripgrep")?;
        status(ry(&["restore", "ripgrep"]).env("SHELL", &shell_path))?;
        check(!grep_opens_ripgrep(shell), "grep was not given back")?;
    }

    if in_ci() && OS == "windows" {
        step("add to the user PATH");
        powershell(
            r"$p = (Get-Item HKCU:\Environment).GetValue('Path', '', 'DoNotExpandEnvironmentNames'); Set-ItemProperty HKCU:\Environment Path ($p.TrimEnd(';') + ';%USERPROFILE%\rustyard-e2e') -Type ExpandString",
        )?;
        status(&mut ry(&["path", "--add"]))?;
        status(&mut ry(&["path", "--add"]))?;
        let user_path =
            powershell(r"(Get-Item HKCU:\Environment).GetValue('Path', '', 'DoNotExpandEnvironmentNames')")?;
        let bin = dirs.bin.to_string_lossy();
        let bin_entries = user_path
            .split(';')
            .filter(|entry| entry.eq_ignore_ascii_case(&bin))
            .count();
        check(
            bin_entries == 1,
            "the bin directory is not in the user PATH exactly once",
        )?;
        check(
            user_path.contains(r"%USERPROFILE%\rustyard-e2e"),
            "an unexpanded PATH entry was expanded",
        )?;
        check(
            powershell(r"(Get-Item HKCU:\Environment).GetValueKind('Path')")? == "ExpandString",
            "the user PATH is no longer REG_EXPAND_SZ",
        )?;
    }

    step("uninstall");
    for app in ["ripgrep", "helix", gui] {
        status(&mut ry(&["uninstall", app, "--yes"]))?;
    }
    let leftovers = [
        rg,
        hx,
        dirs.apps.join("Sniffnet.app"),
        desktop_entry,
        dirs.menu.join("Alacritty.lnk"),
        dirs.data.join("apps").join("ripgrep"),
        dirs.data.join("apps").join("helix"),
        receipt,
    ];
    for left in leftovers {
        check(
            left.symlink_metadata().is_err(),
            &format!("{} is still there", left.display()),
        )?;
    }

    step("oxidize");
    let found = stdout(&mut ry(&["oxidize"]))?;
    check(
        contains_ci(&found, "grep") || contains_ci(&found, "curl"),
        "oxidize finds nothing",
    )?;

    step("output that nobody reads to the end");
    close_after_lines(&mut ry(&["oxidize"]), 0)?;
    close_after_lines(&mut ry(&["search", "a"]), 1)?;

    println!("\nAll of it works on {OS}.");
    Ok(())
}

struct Dirs {
    data: PathBuf,
    bin: PathBuf,
    apps: PathBuf,
    menu: PathBuf,
}

impl Dirs {
    fn find() -> Result<Dirs> {
        if let Some(data) = std::env::var_os("RUSTYARD_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
        {
            return Ok(Dirs {
                bin: data.join("bin"),
                apps: data.join("Applications"),
                menu: data.join("applications"),
                data,
            });
        }
        let home = home()?;
        let apps = home.join("Applications");
        Ok(match OS {
            "windows" => {
                let data = PathBuf::from(env("LOCALAPPDATA")?).join("rustyard");
                Dirs {
                    bin: data.join("bin"),
                    menu: PathBuf::from(env("APPDATA")?).join(r"Microsoft\Windows\Start Menu\Programs\Rustyard Apps"),
                    data,
                    apps,
                }
            }
            os => Dirs {
                data: if os == "macos" {
                    home.join("Library/Application Support/rustyard")
                } else {
                    home.join(".local/share/rustyard")
                },
                bin: home.join(".local/bin"),
                menu: home.join(".local/share/applications"),
                apps,
            },
        })
    }
}

fn step(name: &str) {
    println!("\n== {name}");
}

fn check(ok: bool, failure: &str) -> Result {
    if ok { Ok(()) } else { Err(failure.to_string()) }
}

fn status(command: &mut Command) -> Result {
    let status = command.status().map_err(|e| format!("{command:?}: {e}"))?;
    check(status.success(), &format!("{command:?} failed: {status}"))
}

fn stdout(command: &mut Command) -> Result<String> {
    let output = command
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("{command:?}: {e}"))?;
    check(
        output.status.success(),
        &format!("{command:?} failed: {}", output.status),
    )?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn close_after_lines(command: &mut Command, lines: usize) -> Result {
    let mut child = command
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{command:?}: {e}"))?;
    let pipe = child.stdout.take().ok_or("no pipe to the command's output")?;
    for line in BufReader::new(pipe).lines().take(lines) {
        println!("{}", line.map_err(|e| e.to_string())?);
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    check(
        status.success(),
        &format!("{command:?} failed when its output was closed: {status}"),
    )
}

fn grep_opens_ripgrep(shell: &str) -> bool {
    Command::new(shell)
        .args(["-ic", "grep --version"])
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|out| out.status.success() && String::from_utf8_lossy(&out.stdout).contains("ripgrep"))
}

fn powershell(script: &str) -> Result<String> {
    let out = stdout(Command::new("powershell").args(["-NoProfile", "-Command", script]))?;
    Ok(out.trim_end().to_string())
}

fn with_version(receipt: &str, version: &str) -> String {
    receipt
        .split_inclusive('\n')
        .map(|line| match line.strip_prefix("version = ") {
            Some(rest) => format!(
                "version = \"{version}\"{}",
                &rest[rest.trim_end_matches(['\r', '\n']).len()..]
            ),
            None => line.to_string(),
        })
        .collect()
}

fn contains_ci(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

fn in_ci() -> bool {
    std::env::var_os("CI").is_some_and(|v| !v.is_empty())
}

fn env(name: &str) -> Result<String> {
    std::env::var(name).map_err(|_| format!("{name} is not set"))
}

fn home() -> Result<PathBuf> {
    env(if OS == "windows" { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, text: &str) -> Result {
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn touch(path: &Path) -> Result {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map(drop)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn find_in_path(program: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(program))
        .find(|candidate| is_executable(candidate))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fakes_an_old_version_in_every_version_line() {
        let receipt = "name = \"ripgrep\"\nversion = \"14.1.1\"\r\n[asset]\nversion = 2\nurl = \"x\"";
        assert_eq!(
            with_version(receipt, "0.0.1"),
            "name = \"ripgrep\"\nversion = \"0.0.1\"\r\n[asset]\nversion = \"0.0.1\"\nurl = \"x\""
        );
    }
}
