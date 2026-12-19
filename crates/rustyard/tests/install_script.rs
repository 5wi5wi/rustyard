//! site/install.ps1 in Windows PowerShell, run the way `irm | iex` runs it.
//! Nothing is downloaded: a function shadows Invoke-WebRequest and hands out
//! local files. Every run uses a home of its own (RUSTYARD_HOME skips the
//! registry and PATH).

#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const DOWNLOADS: &str = "https://github.com/rustyardorg/rustyard/releases/latest/download/";

enum Checksum {
    Right,
    Wrong,
    Empty,
    Missing,
}

struct Outcome {
    ok: bool,
    said: String,
    installed: bool,
    /// The addresses asked for, sorted.
    downloads: Vec<String>,
    /// `rustyard-install-*` folders still in TEMP.
    left: Vec<String>,
}

fn temp_dir(tag: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rustyard-test-script-{tag}-{}-{n}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn installed(home: &Path) -> PathBuf {
    home.join("Programs").join("Rustyard").join("rustyard.exe")
}

fn clean_up(home: &Path, dir: &Path) {
    let exe = installed(home);
    if exe.exists() {
        let _ = Command::new(&exe)
            .args(["self", "uninstall"])
            .env("RUSTYARD_HOME", home)
            .stdin(Stdio::null())
            .output();
    }
    std::fs::remove_dir_all(home).ok();
    std::fs::remove_dir_all(dir).ok();
}

/// A path as a single-quoted PowerShell string.
fn quoted(path: &Path) -> String {
    format!("'{}'", path.to_str().unwrap().replace('\'', "''"))
}

/// Runs install.ps1 with the built rustyard.exe as the setup to download.
fn run_script(tag: &str, checksum: Checksum) -> Outcome {
    let dir = temp_dir(&format!("{tag}-dir"));
    let home = temp_dir(&format!("{tag}-home"));
    let temp = dir.join("temp");
    std::fs::create_dir(&temp).unwrap();
    let log = dir.join("downloads.log");
    let sha = dir.join("fixture.sha256");
    let exe = quoted(Path::new(env!("CARGO_BIN_EXE_rustyard")));
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../site/install.ps1");

    // In sha256sum's format, as the release has it.
    let hash = match checksum {
        Checksum::Right => format!("(Get-FileHash -Algorithm SHA256 -LiteralPath {exe}).Hash.ToLowerInvariant()"),
        Checksum::Wrong => "'0' * 64".to_string(),
        Checksum::Empty | Checksum::Missing => String::new(),
    };
    let write_sha = match checksum {
        Checksum::Missing => String::new(),
        Checksum::Empty => format!("[IO.File]::WriteAllText({}, '')", quoted(&sha)),
        Checksum::Right | Checksum::Wrong => format!(
            "[IO.File]::WriteAllText({}, ({hash}) + \"  rustyard-setup.exe`n\")",
            quoted(&sha)
        ),
    };
    // Paths are written out in the function: it would see the variables of
    // install.ps1, which calls it.
    let wrapper = format!(
        r#"$ErrorActionPreference = 'Stop'
function Invoke-WebRequest {{
    param([string]$Uri, [string]$OutFile, [switch]$UseBasicParsing)
    Add-Content -LiteralPath {log} -Value $Uri -Encoding ASCII
    if ($Uri.EndsWith('-setup.exe')) {{ $fixture = {exe} }}
    elseif ($Uri.EndsWith('-setup.exe.sha256')) {{ $fixture = {sha} }}
    else {{ throw "Unexpected download: $Uri" }}
    if (-not (Test-Path -LiteralPath $fixture)) {{ throw "404 Not Found: $Uri" }}
    Copy-Item -LiteralPath $fixture -Destination $OutFile
}}
try {{
    {write_sha}
    Get-Content -Raw -LiteralPath {script} | Invoke-Expression
}} catch {{
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}}
exit 0
"#,
        log = quoted(&log),
        sha = quoted(&sha),
        script = quoted(&script),
    );
    // Windows PowerShell reads a file without a byte order mark as ANSI.
    let file = dir.join("wrapper.ps1");
    std::fs::write(&file, format!("\u{feff}{wrapper}")).unwrap();

    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&file)
        .env("RUSTYARD_HOME", &home)
        .env("TEMP", &temp)
        .env("TMP", &temp)
        // PowerShell 7's modules do not load in Windows PowerShell.
        .env_remove("PSModulePath")
        .stdin(Stdio::null())
        .output()
        .unwrap();

    let log = std::fs::read_to_string(&log).unwrap_or_default();
    let mut downloads: Vec<String> = log.lines().map(str::to_string).collect();
    downloads.sort();
    let left = std::fs::read_dir(&temp)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("rustyard-install-"))
        .collect();
    let outcome = Outcome {
        ok: out.status.success(),
        said: format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
        installed: installed(&home).exists(),
        downloads,
        left,
    };
    clean_up(&home, &dir);
    outcome
}

/// The setup and its checksum, from the newest release, and nothing else.
fn assert_downloads(out: &Outcome) {
    let [setup, sha] = out.downloads.as_slice() else {
        panic!("not two downloads: {:?}\n{}", out.downloads, out.said);
    };
    assert!(
        setup.starts_with(DOWNLOADS) && setup.ends_with("-pc-windows-msvc-setup.exe"),
        "{setup}"
    );
    assert_eq!(*sha, format!("{setup}.sha256"));
}

#[test]
fn a_matching_checksum_installs_silently() {
    let out = run_script("right", Checksum::Right);
    assert!(out.ok, "install.ps1 failed: {}", out.said);
    assert!(out.installed, "no Programs/Rustyard/rustyard.exe: {}", out.said);
    assert_downloads(&out);
    assert!(out.left.is_empty(), "left in TEMP: {:?}", out.left);
}

#[test]
fn a_wrong_checksum_installs_nothing() {
    let out = run_script("wrong", Checksum::Wrong);
    assert!(!out.installed, "installed an unchecked setup: {}", out.said);
    assert!(!out.ok, "install.ps1 reported success: {}", out.said);
    assert!(out.said.contains("does not match its checksum"), "{}", out.said);
    assert!(out.left.is_empty(), "left in TEMP: {:?}", out.left);
}

#[test]
fn an_empty_checksum_installs_nothing_and_says_why() {
    let out = run_script("empty", Checksum::Empty);
    assert!(!out.installed, "installed an unchecked setup: {}", out.said);
    assert!(!out.ok, "install.ps1 reported success: {}", out.said);
    for part in ["checksum", "is empty", "Nothing was installed"] {
        assert!(out.said.contains(part), "no {part} in {}", out.said);
    }
    assert!(out.left.is_empty(), "left in TEMP: {:?}", out.left);
}

#[test]
fn a_missing_checksum_installs_nothing() {
    let out = run_script("missing", Checksum::Missing);
    assert!(!out.installed, "installed an unchecked setup: {}", out.said);
    assert!(!out.ok, "install.ps1 reported success: {}", out.said);
    // It failed on the checksum, not on something before it.
    assert!(
        out.downloads.iter().any(|d| d.ends_with("-setup.exe.sha256")),
        "{:?}\n{}",
        out.downloads,
        out.said
    );
    assert!(out.left.is_empty(), "left in TEMP: {:?}", out.left);
}
