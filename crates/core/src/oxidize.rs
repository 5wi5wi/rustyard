//! "Oxidize your stack": find well-known software on this machine and
//! suggest Rust alternatives. Detection looks for executables on PATH and for
//! applications in the system's app menu; nothing leaves the machine and
//! nothing is ever uninstalled. Also finds registry apps that a package
//! manager installed without Rustyard.

use crate::install::Host;
use crate::manifest::{Kind, Relation};
use crate::pkgmgr::{Manager, extensions, is_executable};
use crate::registry::{App, Incumbent, Index, normalize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Finding<'a> {
    pub incumbent: &'a Incumbent,
    pub found_at: PathBuf,
    /// The commands it was found under, such as `pip` and `pip3`. Empty for
    /// an application that was only found in the app menu.
    pub commands: Vec<String>,
    /// Alternatives to suggest: apps written mainly in Rust.
    pub alternatives: Vec<(&'a App, Relation, Option<&'a str>)>,
    /// Alternatives only partly written in Rust. Named so people know they
    /// exist, but never suggested or picked as replacements.
    pub partial_rust: Vec<&'a App>,
}

pub fn scan(index: &Index) -> Vec<Finding<'_>> {
    let os = crate::platform::Os::current();
    let menu = installed_apps();
    let programs = Programs::new(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    scan_with(
        index,
        |c| programs.find(c).or_else(|| built_in(c, &programs)),
        |a| menu.get(&normalize(a)).cloned(),
    )
    .into_iter()
    .filter(|f| f.incumbent.os.is_empty() || os.is_some_and(|o| f.incumbent.os.contains(&o)))
    .collect()
}

/// An app a package manager has installed, for Rustyard or without it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Present {
    pub id: String,
    pub manager: Manager,
    pub package: String,
}

/// Which of `apps` a package manager on this computer has installed. Goes by
/// the package names in the registry: a program that only shares an app's
/// name can be something else, and Rustyard could not update it.
pub fn installed<'a>(apps: impl IntoIterator<Item = &'a App>, host: &Host) -> Vec<Present> {
    installed_with(apps, host, |m, pkgs| m.installed_of(pkgs))
}

fn installed_with<'a>(
    apps: impl IntoIterator<Item = &'a App>,
    host: &Host,
    list: impl Fn(Manager, &[&'a str]) -> Vec<&'a str>,
) -> Vec<Present> {
    let mut left: Vec<&App> = apps
        .into_iter()
        .filter(|a| a.manifest.kind == Kind::Application)
        .collect();
    let mut found = Vec::new();
    for &m in Manager::preference(host.platform.os) {
        let pkgs: Vec<&str> = left.iter().filter_map(|a| a.manifest.package(m)).collect();
        if pkgs.is_empty() || !host.managers().contains(&m) {
            continue;
        }
        let have = list(m, &pkgs);
        left.retain(|a| {
            let package = a.manifest.package(m).filter(|p| have.contains(p));
            found.extend(package.map(|p| Present {
                id: a.id().to_string(),
                manager: m,
                package: p.to_string(),
            }));
            package.is_none()
        });
    }
    found
}

/// Names PowerShell itself answers to, without a program on PATH.
fn built_in(command: &str, programs: &Programs) -> Option<PathBuf> {
    (cfg!(windows) && ["ls", "cat", "diff", "man"].contains(&command))
        .then(|| programs.find("powershell"))
        .flatten()
}

/// The file names in every PATH directory. Finds what `which` finds, except
/// the Microsoft Store shortcuts named `python`, but a scan looks for a few
/// hundred commands, and asking the disk for each one in each directory with
/// each extension takes seconds on a long PATH.
struct Programs {
    /// No names for a directory that can be searched but not listed.
    dirs: Vec<(PathBuf, Option<HashSet<String>>)>,
    extensions: Vec<String>,
}

impl Programs {
    fn new(path: impl Iterator<Item = PathBuf>) -> Programs {
        let mut seen = HashSet::new();
        let dirs = path
            .filter(|d| !d.as_os_str().is_empty() && seen.insert(d.clone()))
            .filter_map(|d| match std::fs::read_dir(&d) {
                Ok(entries) => {
                    let names = entries.flatten().map(|e| file_key(&e.file_name().to_string_lossy()));
                    let names = names.collect();
                    Some((d, Some(names)))
                }
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Some((d, None)),
                Err(_) => None,
            })
            .collect();
        Programs {
            dirs,
            extensions: extensions(),
        }
    }

    fn find(&self, command: &str) -> Option<PathBuf> {
        let files: Vec<String> = self.extensions.iter().map(|e| format!("{command}{e}")).collect();
        self.dirs.iter().find_map(|(dir, names)| {
            files
                .iter()
                .filter(|f| names.as_ref().is_none_or(|n| n.contains(&file_key(f))))
                .filter(|_| !opens_the_store(command, dir, names.as_ref()))
                .map(|f| dir.join(f))
                .find(|p| is_executable(p))
        })
    }
}

fn opens_the_store(command: &str, dir: &Path, names: Option<&HashSet<String>>) -> bool {
    let versioned = |n: &String| {
        n.strip_prefix("python3.")
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    };
    cfg!(windows)
        && ["python", "python3"].contains(&command)
        && file_key(&dir.to_string_lossy())
            .trim_end_matches('\\')
            .ends_with(r"\microsoft\windowsapps")
        && !names.is_some_and(|n| n.iter().any(versioned))
}

/// File names on Windows and macOS are the same in any case.
fn file_key(name: &str) -> String {
    if cfg!(any(windows, target_os = "macos")) {
        name.to_lowercase()
    } else {
        name.to_string()
    }
}

/// Applications in the Start menu, in /Applications or with a `.desktop`
/// file, by normalized name. Only names are read; nothing is opened or run.
fn installed_apps() -> HashMap<String, PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    let (dirs, ext): (Vec<PathBuf>, &str) = if cfg!(windows) {
        let menu = r"Microsoft\Windows\Start Menu\Programs";
        let all_users = std::env::var_os("ProgramData").map(|d| PathBuf::from(d).join(menu));
        let own = dirs::config_dir().map(|d| d.join(menu));
        (all_users.into_iter().chain(own).collect(), "lnk")
    } else if cfg!(target_os = "macos") {
        (vec!["/Applications".into(), home.join("Applications")], "app")
    } else {
        let dirs = vec![
            "/usr/share/applications".into(),
            "/usr/local/share/applications".into(),
            home.join(".local/share/applications"),
            "/var/lib/flatpak/exports/share/applications".into(),
            home.join(".local/share/flatpak/exports/share/applications"),
            "/var/lib/snapd/desktop/applications".into(),
        ];
        (dirs, "desktop")
    };
    let mut found = HashMap::new();
    for d in dirs {
        collect(&d, ext, 3, &mut found);
    }
    found
}

/// Entries ending in `ext` in `dir` and, at most `depth` levels deep, its folders.
fn collect(dir: &Path, ext: &str, depth: u8, found: &mut HashMap<String, PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext)) {
            let name = if ext == "desktop" {
                std::fs::read_to_string(&path).ok().and_then(|t| desktop_name(&t))
            } else {
                path.file_stem().map(|s| s.to_string_lossy().into_owned())
            };
            if let Some(name) = name {
                found.entry(normalize(&name)).or_insert(path);
            }
        } else if depth > 1 && e.file_type().is_ok_and(|t| t.is_dir()) {
            collect(&path, ext, depth - 1, found);
        }
    }
}

/// The lines of a `.desktop` file's main group.
pub(crate) fn desktop_entry_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .skip_while(|l| *l != "[Desktop Entry]")
        .skip(1)
        .take_while(|l| !l.starts_with('['))
}

/// The untranslated name in a `.desktop` file, unless it is hidden from menus.
fn desktop_name(text: &str) -> Option<String> {
    let entry = || desktop_entry_lines(text);
    if entry().any(|l| l == "NoDisplay=true" || l == "Hidden=true") {
        return None;
    }
    entry().find_map(|l| l.strip_prefix("Name=").map(str::to_string))
}

/// `locate` maps a command name, and `menu` an application's name, to where
/// it is installed.
pub fn scan_with(
    index: &Index,
    locate: impl Fn(&str) -> Option<PathBuf>,
    menu: impl Fn(&str) -> Option<PathBuf>,
) -> Vec<Finding<'_>> {
    index
        .incumbents
        .iter()
        .filter_map(|inc| {
            let mut found_at = None;
            let mut commands = Vec::new();
            for c in &inc.commands {
                if let Some(p) = locate(c) {
                    found_at.get_or_insert(p);
                    commands.push(c.clone());
                }
            }
            let found_at = found_at.or_else(|| inc.apps.iter().find_map(|a| menu(a)))?;
            let (partial, alternatives): (Vec<_>, Vec<_>) = index
                .alternatives_for(inc)
                .into_iter()
                .partition(|(a, ..)| a.partial_rust());
            (!alternatives.is_empty() || !partial.is_empty()).then(|| Finding {
                incumbent: inc,
                found_at,
                commands,
                alternatives,
                partial_rust: partial.into_iter().map(|(a, ..)| a).collect(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::bundled;

    #[test]
    fn detects_from_fake_path() {
        let index = Index::parse(bundled().as_bytes()).unwrap();
        let found = scan_with(
            &index,
            |c| (c == "grep" || c == "code").then(|| PathBuf::from(format!("/usr/bin/{c}"))),
            |_| None,
        );
        let ids: Vec<&str> = found.iter().map(|f| f.incumbent.id.as_str()).collect();
        assert!(ids.contains(&"grep") && ids.contains(&"vscode"), "{ids:?}");
        let grep = found.iter().find(|f| f.incumbent.id == "grep").unwrap();
        assert_eq!(grep.alternatives[0].0.id(), "ripgrep");
    }

    #[test]
    fn finds_registry_apps_by_their_package() {
        use crate::platform::{Arch, Os, Platform};
        let mut index = Index::parse(bundled().as_bytes()).unwrap();
        for a in index.apps.iter_mut() {
            a.manifest.packages.clear();
            if a.id() == "ripgrep" {
                let packages = [("winget", "Some.Id"), ("cargo", "ripgrep"), ("scoop", "ripgrep")];
                a.manifest.packages = packages.map(|(m, p)| (m.into(), p.into())).into();
            }
        }
        let windows = Platform {
            os: Os::Windows,
            arch: Arch::X86_64,
        };
        let host = Host::with_managers(windows, vec![Manager::Winget, Manager::Cargo]);
        let on = |has: &'static [(Manager, &'static str)]| {
            installed_with(&index.apps, &host, move |m, pkgs| {
                pkgs.iter().copied().filter(|p| has.contains(&(m, *p))).collect()
            })
        };
        // Two managers can have it. The one Rustyard prefers is used.
        let want = Present {
            id: "ripgrep".into(),
            manager: Manager::Winget,
            package: "Some.Id".into(),
        };
        assert_eq!(on(&[(Manager::Cargo, "ripgrep"), (Manager::Winget, "Some.Id")]), [want]);
        // Scoop is not on this computer, and WinGet's package has another name.
        assert_eq!(on(&[(Manager::Scoop, "ripgrep"), (Manager::Winget, "ripgrep")]), []);
    }

    #[test]
    fn detects_apps_that_are_not_on_path() {
        let mut index = Index::parse(bundled().as_bytes()).unwrap();
        let inc = index.incumbents.iter_mut().find(|i| i.id == "teamviewer").unwrap();
        inc.apps = vec!["TeamViewer".into()];
        let found = scan_with(
            &index,
            |_| None,
            |a| (a == "TeamViewer").then(|| PathBuf::from("/Applications/TeamViewer.app")),
        );
        assert_eq!(found.len(), 1);
        assert!(found[0].commands.is_empty());
        assert_eq!(found[0].alternatives[0].0.id(), "rustdesk");
    }

    #[test]
    fn partial_rust_is_named_but_not_suggested() {
        let mut index = Index::parse(bundled().as_bytes()).unwrap();
        index.incumbents.iter_mut().find(|i| i.id == "teamviewer").unwrap().apps = vec!["TeamViewer".into()];
        for a in index.apps.iter_mut() {
            a.meta.partial_rust = a.id() == "rustdesk";
        }
        let found = scan_with(
            &index,
            |_| None,
            |a| (a == "TeamViewer").then(|| PathBuf::from("/Applications/TeamViewer.app")),
        );
        // Listed even when nothing else is left to suggest.
        assert_eq!(found.len(), 1);
        assert!(found[0].alternatives.iter().all(|(a, ..)| a.id() != "rustdesk"));
        assert_eq!(
            found[0].partial_rust.iter().map(|a| a.id()).collect::<Vec<_>>(),
            ["rustdesk"]
        );
    }

    #[test]
    fn finds_the_same_programs_as_which() {
        let path = || std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect::<Vec<_>>();
        let programs = Programs::new(path().into_iter());
        let index = Index::parse(bundled().as_bytes()).unwrap();
        let mut commands: Vec<&str> = index
            .incumbents
            .iter()
            .flat_map(|i| &i.commands)
            .map(String::as_str)
            .collect();
        commands.extend(["cargo", "rustc", "no-such-program"]);
        for c in commands {
            if cfg!(windows) && ["python", "python3"].contains(&c) {
                continue;
            }
            assert_eq!(programs.find(c), crate::pkgmgr::which(c), "{c}");
        }
    }

    #[test]
    fn skips_what_cannot_run() {
        let root = crate::archive::tests::temp_dir("programs");
        let (a, b) = (root.join("a"), root.join("b"));
        let file = if cfg!(windows) { "tool.exe" } else { "tool" };
        // A folder with the program's name comes first on PATH.
        std::fs::create_dir_all(a.join(file)).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(b.join(file), "").unwrap();
        crate::install::make_executable(&b.join(file)).unwrap();
        let programs = Programs::new([root.join("missing"), a, b.clone()].into_iter());
        assert_eq!(programs.find("tool"), Some(b.join(file)));
        assert_eq!(programs.find("other"), None);
        std::fs::remove_dir_all(root).ok();
    }

    #[cfg(windows)]
    #[test]
    fn the_store_shortcut_for_python_is_not_python() {
        let root = crate::archive::tests::temp_dir("store python");
        let dir = root.join("Microsoft").join("WindowsApps");
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["python.exe", "python3.exe", "winget.exe"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let find = |c: &str| Programs::new([dir.clone()].into_iter()).find(c);
        assert_eq!(find("python"), None);
        assert_eq!(find("python3"), None);
        assert_eq!(find("winget"), Some(dir.join("winget.exe")));
        std::fs::write(dir.join("python3.13.exe"), "").unwrap();
        assert_eq!(find("python"), Some(dir.join("python.exe")));
        assert_eq!(find("python3"), Some(dir.join("python3.exe")));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn reads_app_menus() {
        let dir = crate::archive::tests::temp_dir("app menu");
        std::fs::create_dir_all(dir.join("Vendor/Deep/Deeper")).unwrap();
        for f in [
            "Visual Studio Code.lnk",
            "Vendor/OneNote.LNK",
            "Vendor/Deep/Deeper/no.lnk",
            "x.txt",
        ] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let mut found = HashMap::new();
        collect(&dir, "lnk", 3, &mut found);
        let mut names: Vec<_> = found.into_keys().collect();
        names.sort();
        assert_eq!(names, ["onenote", "visualstudiocode"]);
        std::fs::remove_dir_all(dir).ok();

        let entry = "[Desktop Entry]\nName[nb]=Kode\nName=Code\n[Desktop Action new]\nName=New Window\n";
        assert_eq!(desktop_name(entry).as_deref(), Some("Code"));
        assert_eq!(desktop_name("[Desktop Entry]\nName=X\nNoDisplay=true\n"), None);
    }
}
