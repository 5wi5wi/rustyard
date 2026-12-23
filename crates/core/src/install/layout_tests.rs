use super::*;
use crate::manifest::Manifest;
use crate::platform::Arch;
use crate::registry::Meta;

const ELF: &[u8] = b"\x7fELF program";
const MACH_O: &[u8] = b"\xcf\xfa\xed\xfe program";

fn app(binaries: &[&str]) -> App {
    let manifest = format!("name = \"Tool\"\nrepository = \"https://github.com/a/tool\"\nbinaries = {binaries:?}");
    App {
        manifest: Manifest::parse(&manifest, "tool").unwrap(),
        meta: Meta::default(),
    }
}

fn host(os: Os) -> Host {
    Host::with_managers(Platform { os, arch: Arch::X86_64 }, Vec::new())
}

fn receipt() -> Receipt {
    Receipt {
        id: "tool".into(),
        name: "Tool".into(),
        version: "1".into(),
        method: Method::Managed { format: Format::Zip },
        source: String::new(),
        verification: Verification::GithubDigest,
        installed_at: 0,
        files: Vec::new(),
        executables: Vec::new(),
        launch: None,
        gui: false,
        replaces: Vec::new(),
        copies: Default::default(),
        sha256: None,
    }
}

type File<'a> = (&'a str, bool, &'a [u8]);

fn unpack(content: &Path, files: &[File]) -> Vec<Extracted> {
    files
        .iter()
        .map(|(path, executable, data)| {
            let file = content.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, data).unwrap();
            Extracted {
                path: PathBuf::from(path),
                executable: *executable,
            }
        })
        .collect()
}

fn on_path(binaries: &[&str], os: Os, files: &[File]) -> Result<Vec<String>> {
    let dir = crate::archive::tests::temp_dir("layout");
    let _cleanup = Cleanup(dir.clone());
    let paths = Paths::under(dir.join("home"));
    let content = dir.join("content");
    let files = unpack(&content, files);
    let r = place(&app(binaries), &host(os), &paths, &content, &files, receipt())?;
    Ok(r.executables
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect())
}

#[test]
fn a_program_named_after_its_platform_gets_its_own_name() {
    for (file, os) in [
        ("tool-linux-amd64", Os::Linux),
        ("tool-aarch64-unknown-linux-musl", Os::Linux),
        ("tool-x86_64-apple-darwin", Os::Macos),
        ("tool-v1.2.3-x86_64-linux", Os::Linux),
        ("tool_linux_x64", Os::Linux),
    ] {
        assert_eq!(
            on_path(&["tool"], os, &[(file, true, ELF)]).unwrap(),
            ["tool"],
            "{file}"
        );
    }
    let windows = [("tool-x86_64-pc-windows-msvc.exe", false, &b"MZ"[..])];
    assert_eq!(on_path(&["tool"], Os::Windows, &windows).unwrap(), ["tool.exe"]);
}

#[test]
fn a_program_with_another_name_is_not_taken_for_the_one_in_the_registry() {
    for file in ["krokiet", "tool-helper-x86_64-apple-darwin", "toolbox", "tool-gui"] {
        assert!(on_path(&["tool"], Os::Linux, &[(file, true, ELF)]).is_err(), "{file}");
    }
}

#[test]
fn the_exact_name_wins_over_a_similar_one() {
    let files = [("tool-linux-amd64", true, ELF), ("bin/tool", true, &b"exact"[..])];
    let dir = crate::archive::tests::temp_dir("layout exact");
    let _cleanup = Cleanup(dir.clone());
    let paths = Paths::under(dir.join("home"));
    let content = dir.join("content");
    let files = unpack(&content, &files);
    let r = place(&app(&["tool"]), &host(Os::Linux), &paths, &content, &files, receipt()).unwrap();
    assert_eq!(r.executables, [paths.bin.join("tool")]);
    assert_eq!(fs::read(&r.executables[0]).unwrap(), b"exact");
}

fn launcher(category: &str, files: &[File]) -> (String, PathBuf, Cleanup) {
    let dir = crate::archive::tests::temp_dir("launcher");
    let cleanup = Cleanup(dir.clone());
    let paths = Paths::under(dir.join("home"));
    let content = dir.join("content");
    let files = unpack(&content, files);
    let mut app = app(&["tool"]);
    app.manifest.category = Some(category.into());
    let gui = Receipt { gui: true, ..receipt() };
    place(&app, &host(Os::Linux), &paths, &content, &files, gui).unwrap();
    let text = fs::read_to_string(paths.desktop_entries.join("rustyard-tool.desktop")).unwrap();
    (text, paths.apps.join("tool"), cleanup)
}

fn icon_line(icon: &Path) -> String {
    format!("Icon={}", icon.to_string_lossy().replace('\\', "\\\\"))
}

fn has_line(text: &str, line: &str) -> bool {
    text.lines().any(|l| l == line)
}

#[test]
fn a_launcher_uses_the_icon_and_categories_the_app_ships() {
    let shipped = b"[Desktop Entry]\nType=Application\nName=Tool\nExec=tool %F\nIcon=org.example.tool\n\
        Categories=Office;WordProcessor;\n[Desktop Action new]\nIcon=other\nCategories=Game;\n";
    let (text, target, _cleanup) = launcher(
        "productivity",
        &[
            ("tool-1/bin/tool", true, ELF),
            ("tool-1/share/applications/org.example.tool.desktop", false, shipped),
            (
                "tool-1/share/icons/hicolor/64x64/apps/org.example.tool.png",
                false,
                b"png",
            ),
            (
                "tool-1/share/icons/hicolor/256x256/apps/org.example.tool.png",
                false,
                b"png",
            ),
            ("tool-1/share/icons/hicolor/512x512/apps/other.png", false, b"png"),
        ],
    );
    let icon = target.join("tool-1/share/icons/hicolor/256x256/apps/org.example.tool.png");
    assert!(has_line(&text, &icon_line(&icon)), "{text}");
    assert!(has_line(&text, "Categories=Office;WordProcessor;"), "{text}");
}

#[test]
fn a_shipped_entry_may_quote_its_program_and_give_its_icon_as_a_file() {
    for exec in ["/usr/bin/tool", "\"/opt/my app/tool\" --new"] {
        for icon in ["org.a.tool", "org.a.tool.png", "/usr/share/pixmaps/org.a.tool.svg"] {
            let shipped = format!("[Desktop Entry]\nExec={exec}\nIcon={icon}\nCategories=Office;\n");
            let (text, target, _cleanup) = launcher(
                "system",
                &[
                    ("tool", true, ELF),
                    ("share/applications/org.a.tool.desktop", false, shipped.as_bytes()),
                    ("share/icons/hicolor/64x64/apps/org.a.tool.png", false, b"png"),
                    ("share/icons/hicolor/64x64/apps/org.a.other.png", false, b"png"),
                ],
            );
            let shown = target.join("share/icons/hicolor/64x64/apps/org.a.tool.png");
            assert!(has_line(&text, &icon_line(&shown)), "{exec} {icon}: {text}");
            assert!(has_line(&text, "Categories=Office;"), "{exec} {icon}: {text}");
        }
    }
}

#[test]
fn a_launcher_without_a_shipped_entry_uses_the_registry_category() {
    let (text, target, _cleanup) = launcher(
        "games",
        &[
            ("bin/tool", true, ELF),
            ("share/icons/hicolor/512x512/apps/tool.png", false, b"png"),
            ("share/icons/hicolor/scalable/apps/tool.svg", false, b"svg"),
            ("share/icons/hicolor/symbolic/apps/tool-symbolic.svg", false, b"svg"),
        ],
    );
    let icon = target.join("share/icons/hicolor/scalable/apps/tool.svg");
    assert!(has_line(&text, &icon_line(&icon)), "{text}");
    assert!(has_line(&text, "Categories=Game;"), "{text}");
}

#[test]
fn a_launcher_does_not_guess_between_icons() {
    let (text, _, _cleanup) = launcher(
        "terminal",
        &[
            ("tool", true, ELF),
            ("share/icons/hicolor/64x64/apps/one.png", false, b"png"),
            ("share/icons/hicolor/64x64/apps/two.png", false, b"png"),
            ("docs/screenshot.png", false, b"png"),
        ],
    );
    assert!(!text.contains("Icon="), "{text}");
    assert!(has_line(&text, "Categories=Utility;"), "{text}");
}

#[test]
fn a_shipped_entry_for_another_program_or_with_odd_categories_is_not_used() {
    let other = b"[Desktop Entry]\nExec=helper\nCategories=Game;\n";
    let odd = b"[Desktop Entry]\nExec=/usr/bin/tool\nCategories=Off ice\\n;\n";
    for shipped in [&other[..], odd] {
        let files = [("tool", true, ELF), ("a.desktop", false, shipped)];
        let (text, _, _cleanup) = launcher("system", &files);
        assert!(has_line(&text, "Categories=System;"), "{text}");
    }
}

#[test]
fn letter_case_does_not_hide_a_program() {
    let windows = [("TopicBench.exe", false, &b"MZ"[..])];
    assert_eq!(
        on_path(&["topicbench"], Os::Windows, &windows).unwrap(),
        ["topicbench.exe"]
    );
}

#[test]
fn an_appimage_goes_by_the_names_in_the_registry() {
    let image = [("wezterm-gui.AppImage", true, ELF)];
    assert_eq!(
        on_path(&["wezterm-gui", "wezterm"], Os::Linux, &image).unwrap(),
        ["wezterm-gui"]
    );
    assert_eq!(
        on_path(&[], Os::Linux, &[("tool.AppImage", true, ELF)]).unwrap(),
        ["tool.AppImage"]
    );
}

#[test]
fn a_program_without_its_executable_bit_is_found() {
    let files = [
        ("tool-1/LICENSE", false, &b"MIT"[..]),
        ("tool-1/libtool.so", false, ELF),
        ("tool-1/tool", false, ELF),
    ];
    assert_eq!(on_path(&[], Os::Linux, &files).unwrap(), ["tool"]);
    assert_eq!(on_path(&[], Os::Macos, &[("tool", false, MACH_O)]).unwrap(), ["tool"]);
}

#[test]
fn executable_documents_and_macos_leftovers_are_not_programs() {
    let files = [
        ("._tool", true, &b"\x00\x05\x16\x07"[..]),
        ("tool-1/LICENSE-APACHE", true, b"Apache"),
        ("tool-1/autocomplete/_tool", true, b"#compdef tool"),
        ("tool-1/tool", true, ELF),
        ("tool-1/tool-helper", true, b"#!/bin/sh\n"),
    ];
    assert_eq!(on_path(&[], Os::Linux, &files).unwrap(), ["tool", "tool-helper"]);
}

#[cfg(unix)]
#[test]
fn a_placed_program_can_be_run() {
    use std::os::unix::fs::PermissionsExt;
    let dir = crate::archive::tests::temp_dir("layout mode");
    let _cleanup = Cleanup(dir.clone());
    let paths = Paths::under(dir.join("home"));
    let content = dir.join("content");
    let files = unpack(&content, &[("tool", false, ELF)]);
    fs::set_permissions(content.join("tool"), fs::Permissions::from_mode(0o644)).unwrap();
    place(&app(&["tool"]), &host(Os::Linux), &paths, &content, &files, receipt()).unwrap();
    let mode = fs::metadata(paths.bin.join("tool")).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
}

#[cfg(windows)]
#[test]
fn a_launcher_works_below_a_folder_with_any_letters() {
    let dir = crate::archive::tests::temp_dir("layout Bjørn 日本");
    let _cleanup = Cleanup(dir.clone());
    let paths = Paths::under(dir.join("home"));
    let content = dir.join("content");
    let cmd = std::env::var_os("ComSpec").unwrap();
    let mut placed = Vec::new();
    for _ in 0..2 {
        let files = unpack(&content, &[("tool.dll", false, b"dll"), ("tool.exe", false, b"")]);
        fs::copy(&cmd, content.join("tool.exe")).unwrap();
        let r = place(&app(&["tool"]), &host(Os::Windows), &paths, &content, &files, receipt()).unwrap();
        receipts::save(&paths, &r).unwrap();
        placed.push(r);
    }
    let r = placed.pop().unwrap();
    assert_eq!(r.executables, [paths.bin.join("tool.cmd")]);
    for name in ["tool", "\"tool\""] {
        use std::os::windows::process::CommandExt;
        let status = Command::new(&cmd)
            .raw_arg(format!("/d /s /c \"{name} /c exit 7\""))
            .env("PATH", &paths.bin)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(7), "{name}");
    }
    assert!(uninstall(&r, &paths, false).unwrap().kept.is_empty());
    assert!(!paths.bin.join("tool.cmd").exists());
}

#[cfg(windows)]
#[test]
fn uninstall_after_an_unfinished_update_removes_the_new_program() {
    let dir = crate::archive::tests::temp_dir("layout unfinished");
    let _cleanup = Cleanup(dir.clone());
    let paths = Paths::under(dir.join("home"));
    let content = dir.join("content");
    let place_version = |data: &[u8]| {
        let files = unpack(&content, &[("tool.exe", false, data)]);
        place(&app(&["tool"]), &host(Os::Windows), &paths, &content, &files, receipt()).unwrap()
    };
    let old = place_version(b"one");
    receipts::save(&paths, &old).unwrap();
    settle(&paths, "tool");
    place_version(b"two");

    let out = uninstall(&old, &paths, false).unwrap();
    assert_eq!(out.kept, Vec::<PathBuf>::new());
    assert!(!paths.bin.join("tool.exe").exists());
}

#[test]
fn files_come_from_the_index_and_never_from_github() {
    let manifest = "name = \"ripgrep\"\nrepository = \"https://github.com/BurntSushi/ripgrep\"";
    let mut a = App {
        manifest: Manifest::parse(manifest, "ripgrep").unwrap(),
        meta: Meta::default(),
    };
    a.meta.latest_version = Some("1.0.0".into());
    let e = plan(&a, &host(Os::Linux), &Config::default(), &[]).unwrap_err();
    assert!(e.0.contains("no release asset for"), "{e}");
}

#[test]
fn a_pulled_file_is_refused_by_its_pinned_checksum() {
    let mut a = app(&[]);
    let pin = "a".repeat(64);
    let route = format!("type = \"zip\"\nurl = \"https://example.com/tool.zip\"\nsha256 = \"{pin}\"");
    a.manifest.install.insert(Os::Linux, toml::from_str(&route).unwrap());
    let block = crate::policy::Block {
        app: "tool".into(),
        versions: Vec::new(),
        sha256: vec![pin],
        reason: "Compromised.".into(),
        date: "2026-12-17".into(),
    };
    let e = plan(&a, &host(Os::Linux), &Config::default(), &[block]).unwrap_err();
    assert!(e.0.contains("was pulled from Rustyard"), "{e}");
}

#[test]
fn a_file_pulled_after_planning_shows_only_in_its_hash() {
    let mut a = app(&[]);
    a.meta.latest_version = Some("1.0.0".into());
    a.meta.assets = vec![Asset {
        name: "tool-x86_64-unknown-linux-musl.tar.gz".into(),
        url: "https://github.com/a/tool/releases/download/1.0.0/tool-x86_64-unknown-linux-musl.tar.gz".into(),
        size: 1,
        digest: None,
    }];
    let bad = "b".repeat(64);
    let block = |app: &str| crate::policy::Block {
        app: app.into(),
        versions: Vec::new(),
        sha256: vec![bad.clone()],
        reason: "Compromised.".into(),
        date: "2026-12-17".into(),
    };
    let blocked = [block("tool"), block("other")];
    let p = plan(&a, &host(Os::Linux), &Config::default(), &blocked).unwrap();
    let Action::Download { check, .. } = &p.action else {
        panic!("not a download: {:?}", p.action);
    };
    assert_eq!(check.pulled, [block("tool")]);
    assert!(check.refuse_pulled("Tool", &"a".repeat(64)).is_ok());
    let e = check.refuse_pulled("Tool", &bad.to_uppercase()).unwrap_err();
    assert_eq!(e.0, "Tool was pulled from Rustyard on 2026-12-17: Compromised.");
}

#[test]
fn an_app_only_in_package_managers_is_planned_without_files() {
    let mut a = app(&[]);
    a.manifest.packages.insert("homebrew".into(), "tool".into());
    let h = Host::with_managers(host(Os::Macos).platform, vec![Manager::Homebrew]);
    for version in [None, Some("v2".to_string())] {
        a.meta.latest_version = version;
        let p = plan_with(&a, &h, &Config::default(), &|_, _| true).unwrap();
        assert!(matches!(p.action, Action::Package { .. }), "{:?}", p.action);
    }
}

#[test]
fn an_archive_that_only_holds_another_is_opened_too() {
    use crate::archive::tests::{tar_gz, temp_dir};
    let dir = temp_dir("layout nested");
    let _cleanup = Cleanup(dir.clone());
    let open = |outer: &[u8], to: &str| {
        let (file, content) = (dir.join("dl"), dir.join(to));
        fs::write(&file, outer).unwrap();
        let files = archive::extract(&file, Format::TarGz, &content).unwrap();
        open_nested(content, files, dir.join(to).join("inner")).unwrap()
    };
    let program = tar_gz(&[("tool", ELF, 0o755)]);
    let (content, files) = open(&tar_gz(&[("x86_64-linux-tool.tar.gz", &program, 0o644)]), "nested");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, Path::new("tool"));
    assert_eq!(fs::read(content.join("tool")).unwrap(), ELF);

    let (content, files) = open(&program, "plain");
    assert_eq!((content, files.len()), (dir.join("plain"), 1));
}

#[test]
fn a_change_to_a_system_installer_keeps_the_old_files_on_record() {
    let dir = crate::archive::tests::temp_dir("layout assisted");
    let _cleanup = Cleanup(dir.clone());
    let paths = Paths::under(dir.join("home"));
    let content = dir.join("content");
    let h = Host::with_managers(Platform::current().unwrap(), Vec::new());
    let name = format!("tool{}", h.platform.exe_suffix());
    let files = unpack(&content, &[(&name, true, ELF)]);
    let old = place(&app(&["tool"]), &h, &paths, &content, &files, receipt()).unwrap();
    receipts::save(&paths, &old).unwrap();
    settle(&paths, "tool");

    let downloads = paths.downloads.join("tool");
    fs::create_dir_all(&downloads).unwrap();
    let mut new = Receipt {
        method: Method::Assisted { format: Format::Deb },
        files: vec![downloads.clone()],
        ..receipt()
    };
    keep_old_files(&paths, &mut new);
    receipts::save(&paths, &new).unwrap();
    assert!(old.executables[0].exists(), "the installer may still be cancelled");

    assert!(uninstall(&new, &paths, false).unwrap().kept.is_empty());
    for p in [&downloads, &old.executables[0], &paths.apps.join("tool")] {
        assert!(!p.exists(), "{}", p.display());
    }
}

#[test]
fn two_rustyards_take_turns_with_files() {
    let dir = crate::archive::tests::temp_dir("layout turns");
    let _cleanup = Cleanup(dir.clone());
    let paths = Paths::under(dir.join("home"));
    let r = receipt();
    receipts::save(&paths, &r).unwrap();
    let turn = take_turn(&paths).unwrap();
    thread::scope(|s| {
        let other = s.spawn(|| remove(&r, &paths, false).unwrap());
        thread::sleep(Duration::from_millis(300));
        assert!(!other.is_finished());
        assert!(receipts::load(&paths, "tool").is_some());
        drop(turn);
        other.join().unwrap();
    });
    assert!(receipts::load(&paths, "tool").is_none());
}

#[test]
fn czkawka_installs_its_terminal_program_and_not_its_window_app() {
    let manifest = include_str!("../../../../registry/apps/czkawka.toml");
    let mut a = App {
        manifest: Manifest::parse(manifest, "czkawka").unwrap(),
        meta: Meta::default(),
    };
    a.meta.latest_version = Some("12.0.2".into());
    a.meta.assets = [
        "linux_czkawka_cli_arm64",
        "linux_czkawka_cli_heif_raw_avif_arm64",
        "linux_czkawka_cli_heif_raw_avif_x86_64",
        "linux_czkawka_cli_musl",
        "linux_czkawka_cli_x86_64",
        "linux_krokiet_all_backends_arm64.zip",
        "linux_krokiet_all_backends_x86_64.zip",
        "windows_czkawka_cli.exe",
    ]
    .map(|name| Asset {
        name: name.into(),
        url: format!("https://github.com/qarmin/czkawka/releases/download/12.0.2/{name}"),
        size: 1,
        digest: None,
    })
    .to_vec();
    for (arch, wanted) in [
        (Arch::X86_64, "linux_czkawka_cli_x86_64"),
        (Arch::Aarch64, "linux_czkawka_cli_arm64"),
    ] {
        let h = Host::with_managers(Platform { os: Os::Linux, arch }, Vec::new());
        let p = plan(&a, &h, &Config::default(), &[]).unwrap();
        assert!(
            matches!(&p.action, Action::Download { file_name, format: Format::Binary, .. } if file_name == wanted),
            "{:?}",
            p.action
        );
    }
}
