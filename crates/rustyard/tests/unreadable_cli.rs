//! What the real binary says and does when a settings file or a receipt does
//! not read: `rustyard` and `rustyard mcp`, run in a home of their own.
//!
//! Nothing here reaches the network or a real package manager. The child's
//! PATH is one folder with a stub in it, and the registry URL is plain HTTP,
//! which Rustyard refuses before it connects, so the bundled index is used.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const OFFLINE: &str = "registry_url = \"http://offline.invalid/index.json\"\n";
const GARBAGE: &str = "id = [not toml";
const NOTE: &str = "The old names could not be moved";
/// For each wait on `rustyard mcp`; a busy CI machine needs a few seconds.
const DEADLINE: Duration = Duration::from_secs(60);

/// Logs its arguments beside itself, answers "what is installed" the way
/// Cargo (`install --list`) and Homebrew (`list --versions`) do, and
/// succeeds. Only shell built-ins: nothing else is on PATH.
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

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Home {
    /// Offline settings, and `manager` as the only program on PATH.
    fn new(tag: &str, manager: &str) -> Home {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rustyard-test-unreadable-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = Home(dir);
        std::fs::create_dir_all(home.stubs()).unwrap();
        std::fs::create_dir_all(home.0.join("receipts")).unwrap();
        home.write("config.toml", OFFLINE);
        let stub = home
            .stubs()
            .join(format!("{manager}{}", if cfg!(windows) { ".cmd" } else { "" }));
        std::fs::write(&stub, STUB).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        home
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

    /// eza as `manager` installed it, with `ls` opening its old program.
    fn takeover(&self, manager: &str) {
        let receipt = receipt("eza", manager);
        self.write(
            "receipts/eza.toml",
            &format!("{receipt}\n[[replaces]]\ncommand = \"ls\"\nmode = \"redirect\"\nprogram = \"eza-old-name\"\n"),
        );
        // Any command brings the script in line with the receipts.
        let out = self.run(&["list"]);
        assert!(out.status.success(), "{}", said(&out));
        assert!(self.script().contains("eza-old-name"), "{}", self.script());
    }

    fn script_file(&self) -> PathBuf {
        self.0.join(if cfg!(windows) { "replace.ps1" } else { "replace.sh" })
    }

    fn script(&self) -> String {
        std::fs::read_to_string(self.script_file()).expect("the generated script")
    }

    /// What the stub was called with, one line per call.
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
            .current_dir(&self.0);
        cmd
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).stdin(Stdio::null()).output().unwrap()
    }

    /// The finished update is on record, with `ls` on the new program.
    fn assert_updated(&self) {
        let saved = self.read("receipts/eza.toml");
        // Cargo's `v` is kept.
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
         [method]\ntype = \"package\"\nmanager = \"{manager}\"\npackage = \"{id}\"\n"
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

/// The stub did the update, and the registry was never contacted.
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
fn an_update_beside_an_unreadable_receipt_succeeds_with_a_warning() {
    let home = Home::new("update-garbage", "cargo");
    home.takeover("cargo");
    let before = home.script();
    home.write("receipts/other.toml", GARBAGE);

    let out = home.run(&["update", "eza", "--yes"]);

    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert_stubbed_update(&home, &out);
    home.assert_updated();
    let warning = format!("warning: {NOTE}");
    let err = stderr(&out);
    let line = err.lines().find(|l| l.starts_with(&warning));
    assert!(line.is_some_and(|l| l.contains("other.toml")), "{}", said(&out));
    assert!(!stdout(&out).contains(NOTE), "{}", said(&out));
    assert_eq!(home.script(), before, "nothing moves until every receipt reads");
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

/// Only verified downloads install unattended, so a package manager's app
/// never gets as far as the note in that loop.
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

/// A script that still opens eza for `ls`, after eza's receipt went away.
/// Another app is installed, which has taken over nothing.
fn home_with_a_leftover_script(tag: &str) -> Home {
    let home = Home::new(tag, "cargo");
    home.write("receipts/ripgrep.toml", &receipt("ripgrep", "cargo"));
    home.takeover("cargo");
    home.remove("receipts/eza.toml");
    home
}

#[test]
fn any_read_command_clears_a_leftover_script_silently() {
    // The same home, but never with a script to clear.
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

    // It was the garbage that kept it.
    home.remove("receipts/other.toml");
    home.run(&["list"]);
    assert!(!home.script_file().exists());
}

/// `rustyard mcp` as a client sees it. Killed when dropped.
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

    /// Send a request and return its result. Everything on stdout must be
    /// the protocol, so the next line has to be the answer.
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

    /// Close stdin, which ends the session, and return what stderr had.
    /// Whatever was still on stdout must be the protocol too.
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

/// A client that cannot ask the user questions updates eza: its approval of
/// the call is the gate, so Rustyard does not ask.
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

/// `request` and `finish` check that stdout holds nothing but the protocol.
#[test]
fn mcp_clears_a_leftover_script_on_start() {
    let home = home_with_a_leftover_script("mcp-cleanup");
    assert!(home.script().contains("eza-old-name"), "{}", home.script());

    let mut mcp = Mcp::start(&home);
    mcp.initialize();
    mcp.finish();

    assert!(!home.script_file().exists(), "{}", home.script());
}

/// Why the two tests below use Homebrew: no agent may update with Cargo.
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

// Not on Windows: Homebrew is the only package manager an agent may use and
// Rustyard does not offer it there, and a direct download needs the network.
#[cfg(unix)]
#[test]
fn mcp_update_beside_an_unreadable_receipt_succeeds_with_a_note() {
    let home = Home::new("mcp-garbage", "brew");
    home.takeover("homebrew");
    let before = home.script();
    home.write("receipts/other.toml", GARBAGE);

    let result = mcp_update(&home);

    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(home.calls(), ["upgrade eza", "list --versions eza"], "{result}");
    home.assert_updated();
    let note = result["structuredContent"]["note"].as_str().expect("a note");
    assert!(note.contains(NOTE) && note.contains("other.toml"), "{note}");
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(text.contains(note), "{text}");
    assert_eq!(home.script(), before, "nothing moves until every receipt reads");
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
