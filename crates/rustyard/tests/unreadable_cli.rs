use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const OFFLINE: &str = "registry_url = \"http://offline.invalid/index.json\"\n";
const GARBAGE: &str = "id = [not toml";
const NOTE: &str = "The old names could not be moved";
const DEADLINE: Duration = Duration::from_secs(60);

// EXTERNAL: `cargo install --list` prints `eza v99.0.0:`, and `brew list --versions` prints `eza 99.0.0`.
#[cfg(windows)]
const STUB: &str = "@echo off\r\n\
    >>\"%~dp0calls.txt\" echo %*\r\n\
    if \"%~2\"==\"--list\" echo eza v99.0.0:\r\n\
    if \"%~1\"==\"list\" echo eza 99.0.0\r\n\
    exit /b 0\r\n";
#[cfg(not(windows))]
const STUB: &str = "#!/bin/sh\n\
    echo \"$*\" >> \"${0%/*}/calls.txt\"\n\
    if [ \"$2\" = --list ]; then echo 'eza v99.0.0:'; fi\n\
    if [ \"$1\" = list ]; then echo 'eza 99.0.0'; fi\n\
    exit 0\n";

// EXTERNAL: Nix's build sandbox has only `sh` in /bin.
fn tool(name: &str) -> String {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
        .unwrap_or_else(|| panic!("{name} is not on PATH"))
        .display()
        .to_string()
}

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Home {
    fn new(tag: &str, manager: &str) -> Home {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rustyard-test-unreadable-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = Home(dir);
        std::fs::create_dir_all(home.stubs()).unwrap();
        std::fs::create_dir_all(home.0.join("receipts")).unwrap();
        home.write("config.toml", OFFLINE);
        home.add_stub(manager);
        home
    }

    fn add_stub(&self, program: &str) {
        let stub = self
            .stubs()
            .join(format!("{program}{}", if cfg!(windows) { ".cmd" } else { "" }));
        std::fs::write(&stub, STUB).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn extend_stub(&self, more: &str) {
        let (file, end) = if cfg!(windows) {
            ("stubs/cargo.cmd", "exit /b 0\r\n")
        } else {
            ("stubs/cargo", "exit 0\n")
        };
        let rest = self.read(file);
        let rest = rest.strip_suffix(end).expect("the stub succeeds");
        self.write(file, &format!("{rest}{more}{end}"));
    }

    fn damage_during_uninstall(&self) {
        self.extend_stub(if cfg!(windows) {
            "echo broken>\"%~dp0..\\receipts\\other.toml\"\r\n"
        } else {
            "echo broken > \"${0%/*}/../receipts/other.toml\"\n"
        });
    }

    fn stubs(&self) -> PathBuf {
        self.0.join("stubs")
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.0.join(file), text).unwrap();
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.0.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
    }

    fn remove(&self, file: &str) {
        std::fs::remove_file(self.0.join(file)).unwrap();
    }

    fn takeover(&self, manager: &str) {
        self.takeover_by("eza", manager, "redirect", "eza-old-name");
    }

    fn takeover_by(&self, id: &str, manager: &str, mode: &str, program: &str) {
        let receipt = receipt(id, manager);
        self.write(
            &format!("receipts/{id}.toml"),
            &format!("{receipt}\n[[replaces]]\ncommand = \"ls\"\nmode = \"{mode}\"\nprogram = \"{program}\"\n"),
        );
        let out = self.run(&["list"]);
        assert!(out.status.success(), "{}", said(&out));
        assert!(self.script().contains(program), "{}", self.script());
    }

    fn script_file(&self) -> PathBuf {
        self.0.join(if cfg!(windows) { "replace.ps1" } else { "replace.sh" })
    }

    fn script(&self) -> String {
        std::fs::read_to_string(self.script_file()).expect("the generated script")
    }

    fn calls(&self) -> Vec<String> {
        let text = std::fs::read_to_string(self.stubs().join("calls.txt")).unwrap_or_default();
        text.lines().map(|l| l.trim().to_string()).collect()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustyard"));
        cmd.args(args)
            .env("RUSTYARD_HOME", &self.0)
            .env("PATH", self.stubs())
            .env("PATHEXT", ".EXE;.CMD")
            .env("HTTPS_PROXY", "http://127.0.0.1:9")
            .env("https_proxy", "http://127.0.0.1:9")
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .current_dir(&self.0);
        cmd
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).stdin(Stdio::null()).output().unwrap()
    }

    fn assert_updated(&self) {
        let saved = self.read("receipts/eza.toml");
        assert!(saved.contains("99.0.0\"") && !saved.contains("0.1.0"), "{saved}");
        assert!(saved.contains("program = \"eza\""), "{saved}");
        assert!(!saved.contains("eza-old-name"), "{saved}");
    }

    fn assert_script_moved(&self) {
        let script = self.script();
        assert!(script.contains("eza") && !script.contains("eza-old-name"), "{script}");
    }
}

fn receipt(id: &str, manager: &str) -> String {
    format!(
        "id = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\nsource = \"{manager}:{id}\"\n\
         verification = \"package-manager\"\ninstalled_at = 1\n\n\
         [method]\ntype = \"package\"\nmanager = \"{manager}\"\npackage = \"{id}\"\n\
         installed_by = \"rustyard\"\n"
    )
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn said(out: &Output) -> String {
    format!("stdout:\n{}\nstderr:\n{}", stdout(out), stderr(out))
}

fn path(p: &Path) -> String {
    p.display().to_string()
}

#[test]
fn settings_that_do_not_parse_are_a_warning_on_stderr() {
    let home = Home::new("config-parse", "cargo");
    home.write("config.toml", "theme = [not toml");

    let out = home.run(&["list"]);

    assert!(out.status.success(), "{}", said(&out));
    let bad = path(&home.0.join("config.toml.bad"));
    assert!(stderr(&out).contains("warning: "), "{}", said(&out));
    assert!(stderr(&out).contains(&bad), "{}", said(&out));
    assert!(!stdout(&out).contains("warning: "), "{}", said(&out));
    assert!(!stdout(&out).contains("config.toml"), "{}", said(&out));
    assert_eq!(home.read("config.toml.bad"), "theme = [not toml");
}

#[test]
fn settings_that_do_not_open_are_a_warning_on_stderr() {
    let home = Home::new("config-open", "cargo");
    home.remove("config.toml");
    std::fs::create_dir(home.0.join("config.toml")).unwrap();

    let out = home.run(&["list"]);

    assert!(out.status.success(), "{}", said(&out));
    assert!(stderr(&out).contains("warning: "), "{}", said(&out));
    assert!(stderr(&out).contains("could not be opened"), "{}", said(&out));
    assert!(!stdout(&out).contains("could not be opened"), "{}", said(&out));
}

fn assert_stubbed_update(home: &Home, out: &Output) {
    assert_eq!(
        home.calls(),
        ["install --locked eza", "install --list"],
        "{}",
        said(out)
    );
    assert!(stderr(out).contains("refusing non-HTTPS URL"), "{}", said(out));
}

#[test]
fn an_update_beside_an_unreadable_receipt_moves_the_old_names_without_a_warning() {
    let home = Home::new("update-garbage", "cargo");
    home.takeover("cargo");
    home.write("receipts/other.toml", GARBAGE);

    let out = home.run(&["update", "eza", "--yes"]);

    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert_stubbed_update(&home, &out);
    home.assert_updated();
    assert!(!said(&out).contains(NOTE), "{}", said(&out));
    home.assert_script_moved();
}

#[test]
fn restore_explains_how_to_handle_an_extra_copy_without_overwriting_the_original() {
    let home = Home::new("extra-copy", "cargo");
    home.takeover("cargo");
    let original = home.read("receipts/eza.toml");
    home.write("receipts/eza - Copy.toml", &original);
    let out = home.run(&["restore", "eza"]);
    assert!(!out.status.success(), "{}", said(&out));
    for hint in ["eza - Copy.toml", "expected eza.toml", "do not overwrite"] {
        assert!(stderr(&out).contains(hint), "{}", said(&out));
    }
    assert_eq!(home.read("receipts/eza.toml"), original);
    std::fs::rename(home.0.join("receipts/eza - Copy.toml"), home.0.join("copy.toml")).unwrap();
    let out = home.run(&["restore", "eza"]);
    assert!(out.status.success(), "{}", said(&out));
}

#[test]
fn plain_self_uninstall_leaves_damaged_receipts_alone() {
    let home = Home::new("keep-damaged", "cargo");
    home.write("receipts/eza.toml", GARBAGE);
    let out = home.run(&["self", "uninstall"]);
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(home.read("receipts/eza.toml"), GARBAGE);
    assert!(home.calls().is_empty());
}

#[test]
fn bulk_uninstall_explains_how_to_recover_a_misfiled_receipt() {
    let home = Home::new("misfiled", "cargo");
    let original = receipt("ripgrep", "cargo");
    home.write("receipts/other.toml", &original);
    let out = home.run(&["self", "uninstall", "--apps"]);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    for hint in ["other.toml", "ripgrep.toml", "move", "reinstall"] {
        assert!(stderr(&out).contains(hint), "{}", said(&out));
    }
    assert!(home.calls().is_empty());
    assert_eq!(home.read("receipts/other.toml"), original);
    std::fs::rename(home.0.join("receipts/other.toml"), home.0.join("receipts/ripgrep.toml")).unwrap();
    let out = home.run(&["self", "uninstall", "--apps"]);
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(home.calls(), ["uninstall ripgrep"]);
}

#[cfg(windows)]
#[test]
fn mixed_case_receipt_agrees_with_individual_lookup_on_windows() {
    let home = Home::new("mixed-case", "cargo");
    home.write("receipts/Ripgrep.TOML", &receipt("ripgrep", "cargo"));
    let out = home.run(&["self", "uninstall", "--apps"]);
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(home.calls(), ["uninstall ripgrep"]);
}

#[test]
fn an_uninstall_beside_an_unreadable_receipt_gives_back_names_its_receipt_does_not_have() {
    for (id, program) in [("eza", "eza"), ("bottom", "btm"), ("not-listed", "not-listed")] {
        for mode in ["redirect", "retire"] {
            for args in [&["uninstall", id, "--yes"][..], &["self", "uninstall", "--apps"]] {
                let home = Home::new("uninstall-unknown", "cargo");
                home.takeover_by(id, "cargo", mode, program);
                home.write(&format!("receipts/{id}.toml"), &receipt(id, "cargo"));
                home.write("receipts/other.toml", GARBAGE);

                let out = home.run(args);

                let case = format!("{args:?}, {id}, {mode}: {}", said(&out));
                if args[0] == "self" {
                    assert_eq!(out.status.code(), Some(1), "{case}");
                    assert!(stderr(&out).contains("other.toml"), "{case}");
                    assert!(home.calls().is_empty(), "{case}");
                    assert!(home.script_file().exists(), "{case}");
                    assert_eq!(home.read(&format!("receipts/{id}.toml")), receipt(id, "cargo"));
                    continue;
                }
                assert_eq!(out.status.code(), Some(0), "{case}");
                assert_eq!(home.calls(), [format!("uninstall {id}")], "{case}");
                assert!(!home.script_file().exists(), "{case}\n{}", home.script());
                assert!(stdout(&out).contains("could not be read (other.toml)"), "{case}");
            }
        }
    }
}

#[test]
fn an_update_with_good_receipts_moves_the_old_names_without_a_warning() {
    let home = Home::new("update-good", "cargo");
    home.takeover("cargo");

    let out = home.run(&["update", "eza", "--yes"]);

    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert_stubbed_update(&home, &out);
    home.assert_updated();
    assert!(!said(&out).contains("warning: "), "{}", said(&out));
    assert!(!said(&out).contains(NOTE), "{}", said(&out));
    home.assert_script_moved();
}

#[test]
fn an_unattended_update_leaves_a_package_managers_app_to_the_user() {
    let home = Home::new("update-auto", "cargo");
    home.takeover("cargo");
    let before = home.read("receipts/eza.toml");
    home.write("config.toml", &format!("{OFFLINE}auto_update = [\"eza\"]\n"));
    home.write("receipts/other.toml", GARBAGE);

    let out = home.run(&["update", "--auto"]);

    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert!(
        stdout(&out).contains("needs your approval: run `rustyard update eza`"),
        "{}",
        said(&out)
    );
    assert!(!said(&out).contains(NOTE), "{}", said(&out));
    assert!(home.calls().is_empty(), "{:?}", home.calls());
    assert_eq!(home.read("receipts/eza.toml"), before);
}

#[test]
fn updates_are_described_first_and_then_run_in_order() {
    let home = Home::new("update-order", "cargo");
    let download = |id: &str| {
        let assets: Vec<Value> = ["x86_64", "aarch64"]
            .iter()
            .flat_map(|arch| {
                ["apple-darwin", "unknown-linux-musl", "pc-windows-msvc"].map(|os| {
                    let name = format!("{id}-{arch}-{os}.tar.gz");
                    json!({ "name": name, "url": format!("https://offline.invalid/{name}"), "size": 1000,
                            "digest": format!("sha256:{}", "a".repeat(64)) })
                })
            })
            .collect();
        json!({
            "manifest": { "name": id, "id": id, "repository": format!("https://github.com/a/{id}") },
            "meta": { "rust_percent": 100, "latest_version": "v2.0.0", "assets": assets },
        })
    };
    let mut index: Value = serde_json::from_str(&registry_with_a_cargo_package()).unwrap();
    let apps = index["apps"].as_array_mut().unwrap();
    apps.insert(0, download("bat"));
    apps.push(download("fd"));
    std::fs::create_dir_all(home.0.join("cache")).unwrap();
    home.write("cache/index.json", &index.to_string());
    home.write("receipts/eza.toml", &receipt("eza", "cargo"));
    for id in ["bat", "fd"] {
        let managed = receipt(id, "cargo").split("[method]").next().unwrap().to_string();
        home.write(
            &format!("receipts/{id}.toml"),
            &format!("{managed}[method]\ntype = \"managed\"\nformat = \"targz\"\n"),
        );
    }

    home.write("staging", "");

    let out = home.run(&["update", "--all", "--yes"]);

    let case = said(&out);
    assert_eq!(out.status.code(), Some(1), "{case}");
    assert_eq!(home.calls(), ["install --locked eza", "install --list"], "{case}");
    let lines = stdout(&out);
    let titles: Vec<&str> = lines
        .lines()
        .filter(|l| ["bat 2", "eza 99", "fd 2"].iter().any(|t| l.starts_with(t)))
        .collect();
    assert_eq!(titles, ["bat 2.0.0", "eza 99.0.0", "fd 2.0.0", "eza 99.0.0"], "{case}");
    let errors = stderr(&out);
    let at = |s: &str| errors.find(s).unwrap_or_else(|| panic!("no {s:?} in {case}"));
    assert!(at("bat: ") < at("running: ") && at("running: ") < at("fd: "), "{case}");
    assert!(errors.contains("error: 2 app(s) could not be updated"), "{case}");
}

#[test]
fn an_update_that_fails_still_tries_every_app_and_ends_with_1() {
    for (args, calls, failed) in [
        (
            &["update", "--all", "--yes"][..],
            &["install --locked eza", "install --list"][..],
            2,
        ),
        (&["update", "--all"], &[], 3),
        (&["update", "--auto"], &[], 2),
        (&["update", "bat", "--yes"], &[], 1),
    ] {
        let home = Home::new("update-fails", "cargo");
        for (id, manager) in [("bat", "homebrew"), ("eza", "cargo"), ("fd", "homebrew")] {
            home.write(&format!("receipts/{id}.toml"), &receipt(id, manager));
        }
        home.write(
            "config.toml",
            &format!("{OFFLINE}auto_update = [\"bat\", \"eza\", \"fd\"]\n"),
        );

        let out = home.run(args);

        let case = format!("{args:?}: {}", said(&out));
        assert_eq!(out.status.code(), Some(1), "{case}");
        assert_eq!(home.calls(), calls, "{case}");
        let missing = stderr(&out).matches("which is not available on this computer").count();
        assert_eq!(missing, failed.min(2), "{case}");
        if failed > 1 {
            let summary = format!("error: {failed} app(s) could not be updated; see above.");
            assert!(stderr(&out).contains(&summary), "{case}");
        }
    }
}

#[test]
fn an_update_lists_a_package_managers_app_without_saying_it_is_not_checked() {
    let home = Home::new("update-lists", "cargo");
    home.write("receipts/eza.toml", &receipt("eza", "cargo"));

    let out = home.run(&["update"]);

    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert!(stdout(&out).contains("0.1.0 → "), "{}", said(&out));
    assert!(!stdout(&out).contains("not checked"), "{}", said(&out));
}

#[test]
fn an_update_the_package_manager_does_not_have_yet_says_so() {
    for (latest, expected) in [
        ("v99.0.0", "eza is installed and up to date in Cargo."),
        (
            "v100.0.0",
            "Cargo does not have 100.0.0 yet, so eza 99.0.0 is installed.",
        ),
    ] {
        let home = Home::new("update-behind", "cargo");
        std::fs::create_dir_all(home.0.join("cache")).unwrap();
        home.write(
            "cache/index.json",
            &registry_with_a_cargo_package().replace("v99.0.0", latest),
        );
        home.write("receipts/eza.toml", &receipt("eza", "cargo"));

        let out = home.run(&["update", "eza", "--yes"]);

        assert_eq!(out.status.code(), Some(0), "{}", said(&out));
        assert!(stdout(&out).contains(expected), "{latest}: {}", said(&out));
        assert_eq!(
            stdout(&out).contains("up to date"),
            latest == "v99.0.0",
            "{latest}: {}",
            said(&out)
        );
    }
}

#[test]
fn a_sync_that_fails_ends_with_1() {
    let home = Home::new("sync-fails", "cargo");
    let out = home.run(&["sync"]);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(stderr(&out).contains("refusing non-HTTPS URL"), "{}", said(&out));
}

#[test]
fn a_closed_output_does_not_stop_an_update_of_everything() {
    for (closed, failing) in [("stdout", false), ("stdout", true), ("stderr", false), ("stderr", true)] {
        let home = Home::new("update-closed", "cargo");
        for id in ["eza", "ripgrep"] {
            home.write(&format!("receipts/{id}.toml"), &receipt(id, "cargo"));
        }
        if failing {
            home.write("receipts/bat.toml", &receipt("bat", "homebrew"));
        }
        let mut child = home
            .command(&["update", "--all", "--yes"])
            .stdin(Stdio::null())
            .stdout(if closed == "stdout" {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stderr(if closed == "stderr" {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .spawn()
            .unwrap();
        drop(child.stdout.take());
        drop(child.stderr.take());
        let status = child.wait().unwrap();

        let case = format!("{closed}, failing: {failing}");
        assert_eq!(
            home.calls(),
            [
                "install --locked eza",
                "install --list",
                "install --locked ripgrep",
                "install --list"
            ],
            "{case}"
        );
        assert_eq!(status.success(), !failing, "{case}");
        if closed == "stdout" {
            assert_eq!(status.code(), Some(i32::from(failing)), "{case}");
        }
    }
}

#[test]
fn a_closed_output_does_not_stop_an_install_or_uninstall() {
    for (args, installed) in [
        (&["install", "eza", "--yes"][..], false),
        (&["uninstall", "eza", "--yes"], true),
    ] {
        let home = Home::new("one-closed", "cargo");
        home.write("config.toml", &format!("{OFFLINE}install_with = \"cargo\"\n"));
        std::fs::create_dir_all(home.0.join("cache")).unwrap();
        home.write("cache/index.json", &registry_with_a_cargo_package());
        if installed {
            home.write("receipts/eza.toml", &receipt("eza", "cargo"));
        }
        let mut child = home
            .command(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        drop(child.stdout.take());
        let status = child.wait().unwrap();

        assert_eq!(status.code(), Some(0), "{args:?}");
        assert_eq!(home.0.join("receipts/eza.toml").exists(), !installed, "{args:?}");
    }
}

#[test]
fn a_question_nobody_can_answer_ends_with_1() {
    let asked: &[&str] = &["install --list"];
    for (args, installed, calls) in [
        (&["install", "eza"][..], false, asked),
        (&["replace", "eza"], false, asked),
        (&["replace", "eza"], true, &[]),
        (&["update", "eza"], true, &[]),
        (&["uninstall", "eza"], true, &[]),
    ] {
        let home = Home::new("no-answer", "cargo");
        home.write("config.toml", &format!("{OFFLINE}install_with = \"cargo\"\n"));
        std::fs::create_dir_all(home.0.join("cache")).unwrap();
        home.write("cache/index.json", &registry_with_a_cargo_package());
        home.add_stub("ls");
        if installed {
            home.write("receipts/eza.toml", &receipt("eza", "cargo"));
        }

        let out = home.run(args);

        let case = format!("{args:?}, installed: {installed}: {}", said(&out));
        assert_eq!(out.status.code(), Some(1), "{case}");
        assert!(
            stderr(&out).contains("Refusing without confirmation; pass --yes."),
            "{case}"
        );
        assert_eq!(home.calls(), calls, "{case}");
        assert_eq!(home.0.join("receipts/eza.toml").exists(), installed, "{case}");
    }
}

#[test]
fn an_app_the_user_had_stays_theirs_until_they_uninstall_it() {
    for leave in [&["unmanage", "eza"][..], &["self", "uninstall", "--apps"]] {
        let home = Home::new("adopted", "cargo");
        home.write("config.toml", &format!("{OFFLINE}install_with = \"cargo\"\n"));
        std::fs::create_dir_all(home.0.join("cache")).unwrap();
        home.write(
            "cache/index.json",
            &registry_with_a_cargo_package().replace("eza-crate", "eza"),
        );
        home.add_stub("ls");
        let theirs = || home.read("receipts/eza.toml").contains("installed_by = \"user\"");

        let out = home.run(&["install", "eza", "--yes"]);
        assert_eq!(out.status.code(), Some(1), "{}", said(&out));
        assert!(stderr(&out).contains("--adopt"), "{}", said(&out));
        assert!(!home.0.join("receipts/eza.toml").exists(), "{}", said(&out));

        let out = home.run(&["install", "eza", "--yes", "--adopt"]);
        assert!(out.status.success() && theirs(), "{}", said(&out));
        assert!(
            home.calls().iter().all(|c| c == "install --list"),
            "adopting only looks: {:?}",
            home.calls()
        );
        let out = home.run(&["update", "eza", "--yes"]);
        assert!(out.status.success() && theirs(), "{}", said(&out));
        let out = home.run(&["replace", "eza", "--yes"]);
        assert!(out.status.success() && theirs(), "{}", said(&out));
        assert!(home.script_file().exists());

        let out = home.run(leave);

        assert!(out.status.success(), "{leave:?}: {}", said(&out));
        assert!(!home.0.join("receipts/eza.toml").exists(), "{leave:?}");
        assert!(!home.script_file().exists(), "{leave:?}: `ls` is the old one again");
        assert!(
            !home.calls().iter().any(|c| c.starts_with("uninstall")),
            "{leave:?}: {:?}",
            home.calls()
        );
    }
}

#[test]
fn an_uninstall_that_cannot_change_the_script_works_and_says_what_is_left() {
    for args in [&["uninstall", "ripgrep", "--yes"][..], &["self", "uninstall", "--apps"]] {
        let home = Home::new("uninstall-blocked", "cargo");
        home.takeover("cargo");
        home.write("receipts/ripgrep.toml", &receipt("ripgrep", "cargo"));
        let script = home.script_file();
        std::fs::remove_file(&script).unwrap();
        std::fs::create_dir(&script).unwrap();
        std::fs::write(script.join("keep"), "").unwrap();

        let out = home.run(args);

        let case = format!("{args:?}: {}", said(&out));
        let repaired_later = args[0] == "uninstall";
        assert_eq!(out.status.code(), Some(if repaired_later { 0 } else { 1 }), "{case}");
        assert!(home.calls().contains(&"uninstall ripgrep".to_string()), "{case}");
        assert!(!home.0.join("receipts/ripgrep.toml").exists(), "{case}");
        assert!(stdout(&out).contains("old name may be left"), "{case}");
        assert!(stdout(&out).contains(&path(&script)), "{case}");

        if repaired_later {
            assert!(stdout(&out).contains("open Rustyard again"), "{case}");
            std::fs::remove_dir_all(&script).unwrap();
            assert!(home.run(&["list"]).status.success());
            assert!(home.script().contains("eza-old-name"), "{}", home.script());
        } else {
            assert!(!stdout(&out).contains("open Rustyard again"), "{case}");
            assert!(stdout(&out).contains("remove Rustyard's lines for eza"), "{case}");
            assert!(stdout(&out).contains("Installed apps"), "Rustyard goes too: {case}");
            let error = "error: some old names may be left; see above.";
            assert_eq!(stderr(&out).trim(), error, "{case}");
        }
    }
}

#[test]
fn uninstalling_rustyard_with_its_apps_clears_the_names_last() {
    let home = Home::new("self-names-last", "cargo");
    home.takeover("cargo");
    home.write("receipts/ripgrep.toml", &receipt("ripgrep", "cargo"));
    let script = home.script_file();
    std::fs::remove_file(&script).unwrap();
    std::fs::create_dir(&script).unwrap();
    std::fs::write(script.join("keep"), "").unwrap();
    home.extend_stub(&if cfg!(windows) {
        "if \"%~2\"==\"ripgrep\" rmdir /s /q \"%~dp0..\\replace.ps1\"\r\n".to_string()
    } else {
        format!(
            "if [ \"$2\" = ripgrep ]; then {} -r \"${{0%/*}}/../replace.sh\"; fi\n",
            tool("rm")
        )
    });

    let out = home.run(&["self", "uninstall", "--apps"]);

    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert_eq!(home.calls(), ["uninstall eza", "uninstall ripgrep"], "{}", said(&out));
    for name in ["replace.sh", "replace.fish", "replace.ps1"] {
        assert!(!home.0.join(name).exists(), "{name}: {}", said(&out));
    }
    assert!(!stdout(&out).contains("old name may be left"), "{}", said(&out));
}

#[test]
fn a_closed_output_does_not_stop_the_uninstall_of_everything() {
    for damaged in [false, true] {
        let home = Home::new("self-closed", "cargo");
        home.takeover("cargo");
        home.write("receipts/ripgrep.toml", &receipt("ripgrep", "cargo"));
        if damaged {
            home.damage_during_uninstall();
        }
        let own = home
            .0
            .join("Programs/Rustyard")
            .join(format!("rustyard{}", std::env::consts::EXE_SUFFIX));
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        std::fs::write(&own, "").unwrap();
        let mut child = home
            .command(&["self", "uninstall", "--apps"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        drop(child.stdout.take());
        let status = child.wait().unwrap();

        assert_eq!(
            home.calls(),
            ["uninstall eza", "uninstall ripgrep"],
            "damaged: {damaged}"
        );
        assert!(!home.script_file().exists(), "damaged: {damaged}: {}", home.script());
        assert!(!own.exists(), "damaged: {damaged}");
        assert_eq!(status.code(), Some(0), "damaged: {damaged}");
    }
}

fn home_with_every_kind_of_line(tag: &str) -> Home {
    let home = Home::new(tag, "cargo");
    home.takeover("cargo");
    let method = "[method]\ntype = \"assisted\"\nformat = \"pkg\"\n";
    let outside = if cfg!(windows) {
        "C:/nowhere/aaa"
    } else {
        "/nowhere/aaa"
    };
    let aaa = receipt("aaa", "cargo");
    let aaa = aaa.split("[method]").next().unwrap();
    home.write("receipts/aaa.toml", &format!("{aaa}files = [\"{outside}\"]\n{method}"));
    home.write("receipts/bat.toml", &receipt("bat", "homebrew"));
    home
}

#[test]
fn uninstalling_every_app_says_what_stays() {
    let home = home_with_every_kind_of_line("self-lines");

    let out = home.run(&["self", "uninstall", "--apps"]);

    let case = said(&out);
    assert_eq!(out.status.code(), Some(1), "{case}");
    assert!(stdout(&out).contains("aaa uninstalled"), "{case}");
    assert!(
        stdout(&out).contains("left in place, because it is not Rustyard's: "),
        "{case}"
    );
    assert!(stdout(&out).contains("nowhere/aaa"), "{case}");
    assert!(
        stdout(&out).contains("aaa was installed by the system installer"),
        "{case}"
    );
    assert!(stderr(&out).lines().any(|l| l.starts_with("bat: ")), "{case}");
}

#[test]
fn a_closed_output_keeps_the_exit_code_of_an_uninstall_of_everything() {
    let home = home_with_every_kind_of_line("self-closed-code");
    let mut child = home
        .command(&["self", "uninstall", "--apps"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let status = child.wait().unwrap();

    assert!(!home.0.join("receipts/aaa.toml").exists());
    assert_eq!(home.calls(), ["uninstall eza"]);
    assert_eq!(status.code(), Some(1));
}

#[test]
fn uninstalling_every_app_says_at_once_what_is_gone() {
    let home = Home::new("self-midway", "cargo");
    home.takeover("cargo");
    home.write("receipts/ripgrep.toml", &receipt("ripgrep", "cargo"));
    home.extend_stub(if cfg!(windows) {
        ":w\r\nif \"%~2\"==\"ripgrep\" if not exist \"%~dp0go\" goto w\r\n"
    } else {
        "while [ \"$2\" = ripgrep ] && [ ! -e \"${0%/*}/go\" ]; do :; done\n"
    });
    let mut child = home
        .command(&["self", "uninstall", "--apps"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while !home.calls().contains(&"uninstall ripgrep".to_string()) {
        assert!(start.elapsed() < DEADLINE);
        std::thread::sleep(Duration::from_millis(20));
    }
    let names_left = home.script_file().exists();
    child.kill().unwrap();
    home.write("stubs/go", "");
    let out = child.wait_with_output().unwrap();

    assert!(!names_left, "{}", said(&out));
    assert!(!home.0.join("receipts/eza.toml").exists());
    assert!(stdout(&out).contains("eza uninstalled"), "{}", said(&out));
}

#[test]
fn uninstalling_every_app_goes_on_when_its_errors_are_not_read() {
    let home = Home::new("self-no-stderr", "cargo");
    home.takeover("cargo");
    home.write("receipts/bat.toml", &receipt("bat", "homebrew"));
    home.write("receipts/ripgrep.toml", &receipt("ripgrep", "cargo"));
    let mut child = home
        .command(&["self", "uninstall", "--apps"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stderr.take());
    child.wait().unwrap();

    assert!(home.0.join("receipts/bat.toml").exists());
    assert_eq!(home.calls(), ["uninstall eza", "uninstall ripgrep"]);
    assert!(!home.script_file().exists(), "{}", home.script());
}

#[test]
fn a_second_try_still_tells_of_a_damaged_receipt() {
    for known in [true, false] {
        let home = Home::new("self-again-damaged", "cargo");
        home.takeover_by("eza", "cargo", "redirect", "eza");
        if !known {
            home.write("receipts/eza.toml", &receipt("eza", "cargo"));
        }
        home.write("receipts/fd.toml", &receipt("fd", "cargo"));
        home.write("receipts/ripgrep.toml", &receipt("ripgrep", "cargo"));
        home.damage_during_uninstall();
        let other = if cfg!(windows) { "replace.sh" } else { "replace.ps1" };
        std::fs::create_dir(home.0.join(other)).unwrap();
        home.extend_stub(&if cfg!(windows) {
            "if \"%~2\"==\"ripgrep\" rmdir \"%~dp0..\\replace.sh\"\r\n".to_string()
        } else {
            format!(
                "if [ \"$2\" = ripgrep ]; then {} \"${{0%/*}}/../replace.ps1\"; fi\n",
                tool("rmdir")
            )
        });

        let out = home.run(&["self", "uninstall", "--apps"]);

        let case = format!("known: {known}: {}", said(&out));
        let text = stdout(&out);
        assert_eq!(out.status.code(), Some(0), "{case}");
        assert!(!home.script_file().exists() && !home.0.join(other).exists(), "{case}");
        assert!(text.contains("other.toml"), "{case}");
        assert!(text.contains("only the old names of eza were given back"), "{case}");
        assert!(!text.contains("names of fd"), "{case}");
    }
}

#[test]
fn uninstalling_every_app_says_only_what_still_holds_at_the_end() {
    let home = Home::new("self-outdated", "cargo");
    home.takeover("cargo");
    home.write("receipts/bat.toml", &receipt("bat", "cargo"));
    let script = home.script_file();
    std::fs::remove_file(&script).unwrap();
    home.extend_stub(if cfg!(windows) {
        ":w\r\nif \"%~2\"==\"bat\" if not exist \"%~dp0go\" goto w\r\n"
    } else {
        "while [ \"$2\" = bat ] && [ ! -e \"${0%/*}/go\" ]; do :; done\n"
    });
    let child = home
        .command(&["self", "uninstall", "--apps"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let blocked = script.with_extension(format!("tmp{}", child.id()));
    std::fs::create_dir(&blocked).unwrap();
    home.write("stubs/go", "");
    let out = child.wait_with_output().unwrap();

    assert_eq!(home.calls(), ["uninstall bat", "uninstall eza"]);
    assert!(!script.exists());
    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert!(!said(&out).contains("could not"), "{}", said(&out));
}

#[test]
fn uninstalling_every_app_tells_of_one_file_once() {
    let home = Home::new("self-one-file", "cargo");
    home.takeover("homebrew");
    for id in ["bat", "fd"] {
        home.write(&format!("receipts/{id}.toml"), &receipt(id, "cargo"));
    }
    std::fs::remove_file(home.script_file()).unwrap();
    home.extend_stub(if cfg!(windows) {
        ":w\r\nif \"%~2\"==\"bat\" if not exist \"%~dp0go\" goto w\r\n"
    } else {
        "while [ \"$2\" = bat ] && [ ! -e \"${0%/*}/go\" ]; do :; done\n"
    });
    let child = home
        .command(&["self", "uninstall", "--apps"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::fs::create_dir(home.script_file().with_extension(format!("tmp{}", child.id()))).unwrap();
    home.write("stubs/go", "");
    let out = child.wait_with_output().unwrap();

    assert_eq!(home.calls(), ["uninstall bat", "uninstall fd"]);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let notes = stdout(&out).matches("a file could not be changed").count();
    assert_eq!(notes, 1, "{}", said(&out));
}

#[test]
fn uninstalling_every_app_tells_of_each_apps_own_names() {
    for freed in [true, false] {
        let home = Home::new("self-own-names", "cargo");
        let named = |id: &str, command: &str| {
            let receipt = receipt(id, "cargo");
            format!("{receipt}\n[[replaces]]\ncommand = \"{command}\"\nmode = \"redirect\"\nprogram = \"{id}\"\n")
        };
        home.write("receipts/fd.toml", &named("fd", "find"));
        home.takeover_by("eza", "cargo", "redirect", "eza");
        home.write("receipts/bat.toml", &receipt("bat", "cargo"));
        home.write("receipts/ripgrep.toml", &receipt("ripgrep", "cargo"));
        home.damage_during_uninstall();
        home.extend_stub(if cfg!(windows) {
            ":w\r\nif \"%~2\"==\"bat\" if not exist \"%~dp0go\" goto w\r\n"
        } else {
            "while [ \"$2\" = bat ] && [ ! -e \"${0%/*}/go\" ]; do :; done\n"
        });
        if freed {
            home.extend_stub(&if cfg!(windows) {
                "if \"%~2\"==\"ripgrep\" for /d %%d in (\"%~dp0..\\replace.tmp*\") do rmdir \"%%d\"\r\n".to_string()
            } else {
                format!(
                    "if [ \"$2\" = ripgrep ]; then {} \"${{0%/*}}\"/../replace.tmp*; fi\n",
                    tool("rmdir")
                )
            });
        }
        let child = home
            .command(&["self", "uninstall", "--apps"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        std::fs::create_dir(home.script_file().with_extension(format!("tmp{}", child.id()))).unwrap();
        home.write("stubs/go", "");
        let out = child.wait_with_output().unwrap();

        let case = format!("freed: {freed}: {}", said(&out));
        assert_eq!(out.status.code(), Some(if freed { 0 } else { 1 }), "{case}");
        for id in ["eza", "fd"] {
            let news = if freed {
                format!("only the old names of {id} were given back")
            } else {
                format!("remove Rustyard's lines for {id} from")
            };
            assert!(stdout(&out).contains(&news), "{case}");
        }
    }
}

// EXTERNAL: Windows gives a program no other documents folder, where PowerShell keeps its profiles.
#[cfg(unix)]
#[test]
fn uninstalling_every_app_ends_with_the_profiles_also_with_a_closed_output() {
    for (freed, closed) in [(false, false), (false, true), (true, true)] {
        let home = Home::new("self-bashrc", "cargo");
        home.takeover("cargo");
        home.write("receipts/ripgrep.toml", &receipt("ripgrep", "cargo"));
        home.damage_during_uninstall();
        let dirs = if cfg!(target_os = "macos") {
            &["Library/Application Support"][..]
        } else {
            &[".local/share", ".config"]
        };
        for dir in dirs {
            let dir = home.0.join("user").join(dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::os::unix::fs::symlink(&home.0, dir.join("rustyard")).unwrap();
        }
        let bashrc = home.0.join("user/.bashrc");
        let line = format!(". '{}' # Rustyard: replaced program names\n", path(&home.script_file()));
        std::fs::write(&bashrc, [line.as_bytes(), b"# bl\xe5b\xe6r\n"].concat()).unwrap();
        if freed {
            home.write("stubs/utf8", &format!("{line}# mine"));
            home.extend_stub(
                "if [ \"$2\" = ripgrep ]; then read -r l < \"${0%/*}/utf8\"; echo \"$l\" > \"${0%/*}/../user/.bashrc\"; fi\n",
            );
        }
        let mut child = home
            .command(&["self", "uninstall", "--apps"])
            .env_remove("RUSTYARD_HOME")
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("ZDOTDIR")
            .env("XDG_CACHE_HOME", home.0.join("user/cache"))
            .env("HOME", home.0.join("user"))
            .env("SHELL", "/bin/bash")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if closed {
            drop(child.stdout.take());
        }
        let out = child.wait_with_output().unwrap();

        let case = format!("freed: {freed}, closed: {closed}: {}", said(&out));
        assert_eq!(out.status.code(), Some(0), "{case}");
        assert_eq!(home.calls(), ["uninstall eza", "uninstall ripgrep"], "{case}");
        assert!(!home.script_file().exists(), "{case}");
        let left = std::fs::read(&bashrc).unwrap();
        let left = String::from_utf8_lossy(&left).contains("# Rustyard: replaced program names");
        assert_eq!(left, !freed, "{case}");
        if !closed {
            assert_eq!(stdout(&out).matches("is not UTF-8 text").count(), 1, "{case}");
        }
    }
}

#[cfg(windows)]
#[test]
fn uninstalling_every_app_says_the_same_only_once() {
    use std::os::windows::fs::OpenOptionsExt;
    let home = Home::new("self-once", "cargo");
    home.takeover("cargo");
    for id in ["bat", "fd", "ripgrep"] {
        home.write(&format!("receipts/{id}.toml"), &receipt(id, "cargo"));
    }
    let mut open = std::fs::OpenOptions::new();
    let held = open.read(true).share_mode(1).open(home.script_file()).unwrap();

    let out = home.run(&["self", "uninstall", "--apps"]);

    drop(held);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let text = stdout(&out);
    let notes: Vec<&str> = text.lines().filter(|l| l.contains("old name may be left")).collect();
    let once: std::collections::BTreeSet<&str> = notes.iter().copied().collect();
    assert!(notes.iter().any(|n| n.contains("lines for eza")), "{}", said(&out));
    assert_eq!(notes.len(), once.len(), "{}", said(&out));
}

fn home_with_a_leftover_script(tag: &str) -> Home {
    let home = Home::new(tag, "cargo");
    home.write("receipts/ripgrep.toml", &receipt("ripgrep", "cargo"));
    home.takeover("cargo");
    home.remove("receipts/eza.toml");
    home
}

#[test]
fn any_read_command_clears_a_leftover_script_silently() {
    let clean = Home::new("cleanup-control", "cargo");
    clean.write("receipts/ripgrep.toml", &receipt("ripgrep", "cargo"));
    for args in [
        &["list"][..],
        &["list", "--json"],
        &["search", "grep"],
        &["install-with"],
        &["auto-update"],
    ] {
        let home = home_with_a_leftover_script("cleanup");
        let out = home.run(args);
        assert!(out.status.success(), "{args:?}: {}", said(&out));
        assert!(!home.script_file().exists(), "{args:?}: {}", home.script());
        assert_eq!(stderr(&out), "", "{args:?}");
        assert_eq!(stdout(&out), stdout(&clean.run(args)), "{args:?}");
    }
}

#[test]
fn a_leftover_script_stays_while_a_receipt_does_not_read() {
    let home = home_with_a_leftover_script("cleanup-garbage");
    let before = std::fs::read(home.script_file()).unwrap();
    home.write("receipts/other.toml", GARBAGE);

    let out = home.run(&["list"]);
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(std::fs::read(home.script_file()).unwrap(), before);

    home.remove("receipts/other.toml");
    home.run(&["list"]);
    assert!(!home.script_file().exists());
}

fn registry_with_a_cargo_package() -> String {
    json!({
        "schema": 1,
        "generated_at": "2099-01-01T00:00:00Z",
        "apps": [{
            "manifest": {
                "name": "eza",
                "id": "eza",
                "repository": "https://github.com/eza-community/eza",
                "category": "terminal",
                "alternatives_to": ["ls"],
                "packages": { "cargo": "eza-crate" },
            },
            "meta": { "description": "A modern alternative to ls", "rust_percent": 91, "latest_version": "v99.0.0" },
        }],
        "incumbents": [{ "id": "ls", "name": "ls", "commands": ["ls"] }],
    })
    .to_string()
}

fn replace_eza(damaged: &[&str]) -> (Home, Output, bool, String) {
    let home = Home::new("replace-install", "cargo");
    home.write("config.toml", &format!("{OFFLINE}install_with = \"cargo\"\n"));
    std::fs::create_dir_all(home.0.join("cache")).unwrap();
    home.write("cache/index.json", &registry_with_a_cargo_package());
    home.add_stub("ls");
    for file in damaged {
        home.write(&format!("receipts/{file}"), GARBAGE);
    }

    let out = home.run(&["replace", "eza", "--yes"]);

    let calls = home.calls();
    let installed = calls.iter().any(|c| c.starts_with("install --locked"));
    let case = format!("damaged: {damaged:?}\n{}\ncalls: {calls:?}", said(&out));
    (home, out, installed, case)
}

#[test]
fn replace_beside_an_unreadable_receipt_installs_nothing() {
    for damaged in [&["other.toml"][..], &["eza.toml", "other.toml"]] {
        let (home, out, installed, case) = replace_eza(damaged);

        assert_ne!(out.status.code(), Some(0), "{case}");
        assert!(stderr(&out).contains("could not be read"), "{case}");
        assert!(stderr(&out).contains("other.toml"), "{case}");
        assert!(!installed, "it was installed first: {case}");
        assert!(!said(&out).contains("Undo with"), "{case}");
        assert!(!home.script_file().exists(), "{case}");
        let mut files: Vec<String> = std::fs::read_dir(home.0.join("receipts"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        files.sort();
        assert_eq!(files, damaged, "{case}");
        for file in damaged {
            assert_eq!(home.read(&format!("receipts/{file}")), GARBAGE, "{case}");
        }
    }
}

#[test]
fn replace_installs_over_the_apps_own_unreadable_receipt() {
    for damaged in [&[][..], &["eza.toml"]] {
        let (home, out, installed, case) = replace_eza(damaged);

        assert_eq!(out.status.code(), Some(0), "{case}");
        assert!(installed, "{case}");
        assert!(stdout(&out).contains("Undo with"), "{case}");
        let saved = home.read("receipts/eza.toml");
        for line in ["id = \"eza\"", "command = \"ls\"", "program = \"eza\""] {
            assert!(saved.contains(line), "{line} is missing: {saved}\n{case}");
        }
        let script = home.script();
        assert!(script.contains("ls") && script.contains("eza"), "{script}\n{case}");
        if damaged.is_empty() {
            assert!(!home.0.join("receipts/eza.toml.bad").exists(), "{case}");
        } else {
            assert_eq!(home.read("receipts/eza.toml.bad"), GARBAGE, "{case}");
        }
    }
}

#[test]
fn restore_beside_an_unreadable_receipt_says_the_way_out_and_it_works() {
    let takes = |id: &str, name: &str, mode: &str| {
        format!(
            "{}\n[[replaces]]\ncommand = \"{name}\"\nmode = \"{mode}\"\nprogram = \"{id}-program\"\n",
            receipt(id, "cargo")
        )
    };
    for mode in ["redirect", "retire"] {
        let home = Home::new("restore-way-out", "cargo");
        home.write("receipts/other.toml", &takes("other", "cat", mode));
        home.write("receipts/ripgrep.toml", &takes("ripgrep", "grep", "redirect"));
        home.takeover("cargo");
        let before = home.script();
        assert!(before.contains("other-program"), "{before}");
        home.write("receipts/other.toml", GARBAGE);

        let out = home.run(&["restore", "eza"]);

        assert_ne!(out.status.code(), Some(0), "{mode}: {}", said(&out));
        assert_eq!(home.script(), before, "{mode}");
        assert!(
            stderr(&out).contains("move what could not be read somewhere else"),
            "{mode}: no way out: {}",
            said(&out)
        );

        std::fs::rename(home.0.join("receipts/other.toml"), home.0.join("moved.toml")).unwrap();
        let out = home.run(&["restore", "eza"]);

        assert_eq!(out.status.code(), Some(0), "{mode}: {}", said(&out));
        let script = home.script();
        for gone in ["eza-old-name", "other-program", "'ls'", "ls=", "'cat'", "cat="] {
            assert!(!script.contains(gone), "{mode}: {gone} is left: {script}");
        }
        assert!(script.contains("ripgrep-program"), "{mode}: {script}");
    }
}

struct Mcp {
    child: Child,
    lines: mpsc::Receiver<String>,
    errors: Option<std::thread::JoinHandle<String>>,
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Mcp {
    fn start(home: &Home) -> Mcp {
        let mut child = home
            .command(&["mcp"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (tx, lines) = mpsc::channel();
        let out = BufReader::new(child.stdout.take().unwrap());
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut err = child.stderr.take().unwrap();
        let errors = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = err.read_to_end(&mut bytes);
            String::from_utf8_lossy(&bytes).into_owned()
        });
        Mcp {
            child,
            lines,
            errors: Some(errors),
        }
    }

    fn send(&mut self, msg: &Value) {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, id: u64, method: &str, params: Value) -> Value {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let line = self
            .lines
            .recv_timeout(DEADLINE)
            .unwrap_or_else(|e| panic!("no answer to {method}: {e}"));
        let answer: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line}"));
        assert_eq!(answer["jsonrpc"], "2.0", "{answer}");
        assert_eq!(answer["id"], id, "{answer}");
        assert!(answer["result"].is_object(), "{answer}");
        answer["result"].clone()
    }

    fn initialize(&mut self) {
        let hello = json!({
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" },
        });
        assert_eq!(self.request(0, "initialize", hello)["serverInfo"]["name"], "rustyard");
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    }

    fn finish(mut self) -> String {
        drop(self.child.stdin.take());
        let start = Instant::now();
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(start.elapsed() < DEADLINE, "`rustyard mcp` did not end with its input");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(status.success(), "{status}");
        loop {
            match self.lines.recv_timeout(DEADLINE) {
                Ok(line) => {
                    let msg: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line}"));
                    assert_eq!(msg["jsonrpc"], "2.0", "{line}");
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(e) => panic!("stdout did not end with `rustyard mcp`: {e}"),
            }
        }
        self.errors.take().unwrap().join().unwrap()
    }
}

fn mcp_update(home: &Home) -> Value {
    let mut mcp = Mcp::start(home);
    mcp.initialize();
    let result = mcp.request(
        1,
        "tools/call",
        json!({ "name": "update", "arguments": { "app": "eza" } }),
    );
    let errors = mcp.finish();
    assert!(errors.contains("refusing non-HTTPS URL"), "{errors}");
    result
}

#[test]
fn mcp_clears_a_leftover_script_on_start() {
    let home = home_with_a_leftover_script("mcp-cleanup");
    assert!(home.script().contains("eza-old-name"), "{}", home.script());

    let mut mcp = Mcp::start(&home);
    mcp.initialize();
    mcp.finish();

    assert!(!home.script_file().exists(), "{}", home.script());
}

#[test]
fn mcp_does_not_update_a_cargo_app() {
    let home = Home::new("mcp-cargo", "cargo");
    home.takeover("cargo");
    let before = home.read("receipts/eza.toml");

    let result = mcp_update(&home);

    assert_eq!(result["isError"], true, "{result}");
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Nothing was changed"), "{text}");
    assert!(home.calls().is_empty(), "{:?}", home.calls());
    assert_eq!(home.read("receipts/eza.toml"), before);
}

#[cfg(unix)]
#[test]
fn mcp_update_beside_an_unreadable_receipt_moves_the_old_names_without_a_note() {
    let home = Home::new("mcp-garbage", "brew");
    home.takeover("homebrew");
    home.write("receipts/other.toml", GARBAGE);

    let result = mcp_update(&home);

    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(home.calls(), ["upgrade eza", "list --versions eza"], "{result}");
    home.assert_updated();
    let data = result["structuredContent"].as_object().unwrap();
    assert_eq!(data.get("note"), Some(&Value::Null), "{result}");
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(!text.contains(NOTE), "{text}");
    home.assert_script_moved();
}

#[cfg(unix)]
#[test]
fn mcp_update_with_good_receipts_has_no_note() {
    let home = Home::new("mcp-good", "brew");
    home.takeover("homebrew");

    let result = mcp_update(&home);

    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(home.calls(), ["upgrade eza", "list --versions eza"], "{result}");
    home.assert_updated();
    let data = result["structuredContent"].as_object().unwrap();
    assert_eq!(data.get("note"), Some(&Value::Null), "{result}");
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(!text.contains(NOTE), "{text}");
    home.assert_script_moved();
}

#[cfg(unix)]
const REMOVALS: [(&str, &str, &str, &str); 2] = [
    (
        "apt",
        "apt-get",
        "-s remove -y eza",
        "Remv eza-themes [1.0]\nRemv eza [99.0.0]\n",
    ),
    (
        "dnf",
        "rpm",
        "-e --test eza",
        "error: Failed dependencies:\n\teza >= 1 is needed by (installed) eza-themes-1.0-1.fc45.noarch\n",
    ),
];

#[cfg(unix)]
fn system_manager(manager: &str, asked: &str, answer: &str, code: u8) -> Home {
    let home = Home::new("system-removal", "pkexec");
    for program in ["apt-get", "dnf", "rpm"] {
        home.add_stub(program);
    }
    let stream = if asked == "rpm" { " >&2" } else { "" };
    let script =
        format!("#!/bin/sh\necho \"$*\" >> \"${{0%/*}}/calls.txt\"\nprintf '%s' '{answer}'{stream}\nexit {code}\n");
    home.write(&format!("stubs/{asked}"), &script);
    home.write("receipts/eza.toml", &receipt("eza", manager));
    home
}

#[cfg(unix)]
#[test]
fn an_uninstall_that_would_remove_other_packages_is_refused() {
    for (manager, asked, question, answer) in REMOVALS {
        let code = u8::from(manager == "dnf");
        let home = system_manager(manager, asked, answer, code);
        let out = home.run(&["uninstall", "eza", "--yes"]);
        assert_eq!(out.status.code(), Some(1), "{manager}: {}", said(&out));
        let why = stderr(&out);
        assert!(
            why.contains("eza-themes") && why.contains("Nothing was removed"),
            "{why}"
        );
        assert_eq!(home.calls(), [question], "{manager}: only the question was asked");
        assert!(home.0.join("receipts/eza.toml").exists(), "{manager}: still managed");
    }
}

#[cfg(unix)]
#[test]
fn an_uninstall_that_cannot_be_checked_first_is_refused() {
    for (manager, asked, question, _) in REMOVALS {
        let home = system_manager(manager, asked, "E: something is broken", 100);
        let out = home.run(&["uninstall", "eza", "--yes"]);
        assert_eq!(out.status.code(), Some(1), "{manager}: {}", said(&out));
        assert!(stderr(&out).contains("Nothing was removed"), "{}", stderr(&out));
        assert_eq!(home.calls(), [question], "{manager}: only the question was asked");
        assert!(home.0.join("receipts/eza.toml").exists(), "{manager}: still managed");
    }
}

#[cfg(unix)]
#[test]
fn an_uninstall_that_removes_only_the_app_goes_ahead() {
    for (manager, asked, question, _) in REMOVALS {
        let answer = if manager == "apt" { "Remv eza [99.0.0]\n" } else { "" };
        let home = system_manager(manager, asked, answer, 0);
        let out = home.run(&["uninstall", "eza", "--yes"]);
        assert!(out.status.success(), "{manager}: {}", said(&out));
        let calls = home.calls();
        assert_eq!(calls.len(), 2, "{calls:?}");
        assert_eq!(calls[0], question);
        assert!(calls[1].ends_with("remove -y eza"), "{calls:?}");
        assert!(!home.0.join("receipts/eza.toml").exists(), "{manager}: forgotten");
    }
}

#[cfg(unix)]
fn homebrew_with(versions_after_removal: &str) -> Home {
    let home = Home::new("homebrew-removal", "brew");
    let listed = if versions_after_removal.is_empty() {
        "exit 1".to_string()
    } else {
        format!("echo 'eza {versions_after_removal}'")
    };
    home.write(
        "stubs/brew",
        &format!(
            "#!/bin/sh\necho \"$*\" >> \"${{0%/*}}/calls.txt\"\nif [ \"$1\" = list ]; then {listed}; fi\nexit 0\n"
        ),
    );
    home.write("receipts/eza.toml", &receipt("eza", "homebrew"));
    home
}

#[cfg(unix)]
#[test]
fn an_older_version_homebrew_leaves_behind_is_reported() {
    let home = homebrew_with("98.0.0");
    let out = home.run(&["uninstall", "eza", "--yes"]);
    assert!(out.status.success(), "{}", said(&out));
    let told = said(&out);
    assert!(!told.contains("eza uninstalled"), "{told}");
    assert!(
        told.contains("98.0.0") && told.contains("brew uninstall --force eza"),
        "{told}"
    );
    assert_eq!(home.calls(), ["uninstall eza", "list --versions eza"]);
}

#[cfg(unix)]
#[test]
fn an_app_homebrew_removed_completely_is_reported_as_uninstalled() {
    let home = homebrew_with("");
    let out = home.run(&["uninstall", "eza", "--yes"]);
    assert!(out.status.success(), "{}", said(&out));
    let told = said(&out);
    assert!(told.contains("eza uninstalled") && !told.contains("--force"), "{told}");
}
