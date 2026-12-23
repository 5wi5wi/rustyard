//! Compatibility tests, run by the Compat workflow on a machine of each
//! platform (see `rustyard_core::compat`).
//!
//!   rustyard-compat due <index.json> <compat.json>
//!       Print, as a JSON array, the keys of the platforms (`linux-x86_64`)
//!       with at least one application due a test.
//!
//!   rustyard-compat test <index.json> <compat.json> <out.json> [--minutes N] [--only id,id]
//!       On this machine, install every application due a test here, most
//!       starred first, the way `rustyard install` would but into a folder of
//!       its own, and start each program it placed once. Write the reports to
//!       `out.json` after each application, and before it a failed report
//!       that the test did not finish, which stands if the machine stops. Stops starting new applications
//!       after `--minutes` (default 45). This runs other people's programs:
//!       run it only on a throwaway machine with no secrets.
//!
//!   rustyard-compat merge <index.json> <compat.json> <out.json> <platform>=<results.json>...
//!       Take from each results file the reports for its platform about
//!       applications that were due there, and write the merged results to
//!       `out.json`. Lists the failures in `failures.md` next to `out.json`.
//!       Prints how many reports were taken.
//!
//!   rustyard-compat published-file <name> <out>
//!       Downloads a file of the `registry` release, and tries again when
//!       GitHub does not answer.
//!
//! `compat.json` may be missing: nothing has been tested yet.

use rustyard_core::compat::{self, Exit, Outcome, Report, Results};
use rustyard_core::config::Config;
use rustyard_core::install::{self, Action, Host, Plan};
use rustyard_core::manifest::Source;
use rustyard_core::paths::Paths;
use rustyard_core::platform::{Os, Platform};
use rustyard_core::policy::{now_secs, rfc3339};
use rustyard_core::registry::{App, Index};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

#[path = "rustyard-registry/published_file.rs"]
mod published_file;

const START_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_PROGRAMS: usize = 5;
const STDERR_MAX: u64 = 16 * 1024;

type Result<T = ()> = std::result::Result<T, String>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["due", index, results] => due(Path::new(index), Path::new(results)),
        ["test", index, results, out, rest @ ..] => {
            test_options(rest).and_then(|o| test(Path::new(index), Path::new(results), Path::new(out), &o))
        }
        ["merge", index, results, out, files @ ..] if !files.is_empty() => {
            merge(Path::new(index), Path::new(results), Path::new(out), files)
        }
        ["published-file", name, out] => published_file::published_file(name, Path::new(out)),
        _ => Err("usage: rustyard-compat due <index.json> <compat.json>\n       \
                  rustyard-compat test <index.json> <compat.json> <out.json> [--minutes N] [--only id,id]\n       \
                  rustyard-compat merge <index.json> <compat.json> <out.json> <platform>=<results.json>...\n       \
                  rustyard-compat published-file <name> <out>"
            .into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn read_index(path: &Path) -> Result<Index> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Index::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn read_results(path: &Path) -> Result<Results> {
    match fs::read(path) {
        Ok(bytes) => Results::parse(&bytes).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Results::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn write_results(path: &Path, results: &Results) -> Result {
    let json = serde_json::to_string_pretty(results).map_err(|e| e.to_string())?;
    fs::write(path, json + "\n").map_err(|e| format!("{}: {e}", path.display()))
}

/// The plan for `app` on `platform` when the test can follow it: a download
/// Rustyard places itself, from files the index lists, so planning needs no
/// GitHub request. Package managers and system installers are left to their
/// own checks.
fn testable_plan(index: &Index, app: &App, platform: Platform) -> Option<Plan> {
    let fixed_url = app
        .manifest
        .install
        .get(&platform.os)
        .is_some_and(|o| matches!(o.source(), Ok(Source::Url(_))));
    if !app.supports(platform.os) || app.meta.assets.is_empty() && !fixed_url {
        return None;
    }
    let host = Host::with_managers(platform, Vec::new());
    let config = Config {
        use_package_managers: false,
        install_with: None,
        ..Config::default()
    };
    let plan = install::plan(app, &host, &config, &index.blocked).ok()?;
    match &plan.action {
        Action::Download { format, .. } if format.is_managed() => Some(plan),
        _ => None,
    }
}

/// Applications due a test on `platform`, most starred first.
fn due_on<'a>(index: &'a Index, results: &Results, platform: Platform) -> Vec<&'a App> {
    let mut apps: Vec<&App> = index
        .apps
        .iter()
        .filter(|a| results.due(a, platform, now_secs()) && testable_plan(index, a, platform).is_some())
        .collect();
    apps.sort_by_key(|a| std::cmp::Reverse(a.meta.stars));
    apps
}

fn due(index: &Path, results: &Path) -> Result {
    let index = read_index(index)?;
    let results = read_results(results)?;
    let platforms: Vec<String> = Platform::TARGETS
        .into_iter()
        .filter(|p| {
            let n = due_on(&index, &results, *p).len();
            eprintln!("{}: {n} due", p.key());
            n > 0
        })
        .map(Platform::key)
        .collect();
    println!("{}", serde_json::to_string(&platforms).map_err(|e| e.to_string())?);
    Ok(())
}

struct TestOptions {
    minutes: u64,
    only: Vec<String>,
}

fn test_options(args: &[&str]) -> Result<TestOptions> {
    let mut o = TestOptions {
        minutes: 45,
        only: Vec::new(),
    };
    let mut args = args.iter().copied();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg {
            "--minutes" => o.minutes = value()?.parse().map_err(|_| "--minutes takes a number".to_string())?,
            "--only" => {
                o.only = value()?
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect()
            }
            _ => return Err(format!("unknown option {arg}")),
        }
    }
    Ok(o)
}

fn test(index_path: &Path, results_path: &Path, out: &Path, o: &TestOptions) -> Result {
    let index = read_index(index_path)?;
    let results = read_results(results_path)?;
    let platform = Platform::current().ok_or("this platform is not one Rustyard supports")?;
    let mut apps = due_on(&index, &results, platform);
    if !o.only.is_empty() {
        apps.retain(|a| o.only.iter().any(|id| id == a.id()));
    }
    println!("{}: {} applications due", platform.key(), apps.len());
    let work = std::env::temp_dir().join(format!("rustyard-compat-{}", std::process::id()));
    let started = Instant::now();
    let mut tested = Results::new();
    write_results(out, &tested)?;
    for app in apps {
        if started.elapsed() > Duration::from_secs(o.minutes * 60) {
            println!("time is up; the rest wait for the next run");
            break;
        }
        let Some(plan) = testable_plan(&index, app, platform) else {
            continue;
        };
        tested.record(app.id(), unfinished(&plan, platform));
        write_results(out, &tested)?;
        let report = test_one(app, &plan, platform, &work.join(app.id()));
        println!(
            "{} {}: {}",
            app.id(),
            plan.version,
            match report.outcome {
                Outcome::Starts => "starts".to_string(),
                Outcome::Fails => format!("FAILS: {}", report.detail.as_deref().unwrap_or("")),
            }
        );
        tested.record(app.id(), report);
        write_results(out, &tested)?;
    }
    let _ = fs::remove_dir_all(&work);
    Ok(())
}

/// Kept if the machine stops while testing an application, so the next run
/// moves on to the others instead of trying it again.
fn unfinished(plan: &Plan, platform: Platform) -> Report {
    Report {
        platform,
        version: plan.version.clone(),
        sha256: None,
        outcome: Outcome::Fails,
        tested_at: rfc3339(now_secs()),
        detail: Some("the test did not finish in the time it had".into()),
    }
}

fn test_one(app: &App, plan: &Plan, platform: Platform, root: &Path) -> Report {
    let _ = fs::remove_dir_all(root);
    let paths = Paths {
        isolated: true,
        ..Paths::under(root.to_path_buf())
    };
    let host = Host::with_managers(platform, Vec::new());
    let report = |outcome, sha256: Option<String>, detail: Option<String>| Report {
        platform,
        version: plan.version.clone(),
        sha256,
        outcome,
        tested_at: rfc3339(now_secs()),
        detail: detail.map(|d| compat::detail(&d)),
    };
    let receipt = match install::execute(plan, app, &host, &paths, false, &mut |_| {}) {
        Ok(installed) => installed.receipt,
        Err(e) => return report(Outcome::Fails, None, Some(format!("installing failed: {e}"))),
    };
    let programs = programs(&receipt.executables, receipt.launch.as_deref());
    let failure = if programs.is_empty() {
        Some("it installed no program to start".to_string())
    } else {
        programs.iter().find_map(|p| {
            start(p, platform.os, &root.join("home")).err().map(|why| {
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                format!("{name} did not start: {why}")
            })
        })
    };
    let _ = install::uninstall(&receipt, &paths, false);
    let _ = fs::remove_dir_all(root);
    match failure {
        Some(why) => report(Outcome::Fails, receipt.sha256, Some(why)),
        None => report(Outcome::Starts, receipt.sha256, None),
    }
}

/// The programs to start: those placed on PATH, else what "Open" starts.
fn programs(executables: &[PathBuf], launch: Option<&Path>) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = executables.iter().take(MAX_PROGRAMS).cloned().collect();
    if list.is_empty()
        && let Some(launch) = launch
    {
        list.push(bundle_executable(launch).unwrap_or_else(|| launch.to_path_buf()));
    }
    list
}

/// The program inside a macOS `.app` bundle: the one its Info.plist names,
/// else the only one in `Contents/MacOS`.
fn bundle_executable(bundle: &Path) -> Option<PathBuf> {
    if bundle.extension().is_none_or(|x| x != "app") {
        return None;
    }
    let macos = bundle.join("Contents").join("MacOS");
    let named = fs::read_to_string(bundle.join("Contents").join("Info.plist"))
        .ok()
        .and_then(|plist| plist_string(&plist, "CFBundleExecutable"))
        .map(|name| macos.join(name))
        .filter(|p| p.is_file());
    named.or_else(|| {
        let files: Vec<PathBuf> = fs::read_dir(&macos)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect();
        match files.as_slice() {
            [only] => Some(only.clone()),
            _ => None,
        }
    })
}

/// The `<string>` after `<key>key</key>` in an XML property list.
fn plist_string(plist: &str, key: &str) -> Option<String> {
    let after = &plist[plist.find(&format!("<key>{key}</key>"))?..];
    let start = after.find("<string>")? + "<string>".len();
    let end = start + after[start..].find("</string>")?;
    Some(after[start..end].trim().to_string())
}

/// Start `program` with `--version`, then `--help` if that did not start
/// it, and say why when neither did.
fn start(program: &Path, os: Os, home: &Path) -> std::result::Result<(), String> {
    let mut why = String::new();
    for arg in ["--version", "--help"] {
        let (exit, stderr) = run(program, arg, home);
        if compat::started(&exit, &stderr, os) {
            return Ok(());
        }
        why = match exit {
            Exit::NotStarted(e) => e,
            _ if !stderr.trim().is_empty() => stderr,
            Exit::Code(c) if os == Os::Windows => format!("exit code {:#X}", c as u32),
            Exit::Code(c) => format!("exit code {c}"),
            Exit::Signal(s) => format!("killed by signal {s}"),
            Exit::TimedOut => "timed out".into(),
        };
    }
    Err(why)
}

/// Run `program arg` with no input, a home folder of its own and none of the
/// CI runner's variables, and stop it after [`START_TIMEOUT`].
fn run(program: &Path, arg: &str, home: &Path) -> (Exit, String) {
    let _ = fs::create_dir_all(home);
    let stderr_file = home.join(format!("stderr-{}", std::process::id()));
    let Ok(stderr) = fs::File::create(&stderr_file) else {
        return (
            Exit::NotStarted("cannot create a file for its output".into()),
            String::new(),
        );
    };
    let mut cmd = Command::new(program);
    cmd.arg(arg)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr)
        .current_dir(home);
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy();
        if ["GITHUB_", "ACTIONS_", "RUNNER_", "INPUT_"]
            .iter()
            .any(|p| key.starts_with(p))
        {
            cmd.env_remove(key.as_ref());
        }
    }
    if cfg!(unix) {
        cmd.env("HOME", home);
    }
    let exit = match cmd.spawn() {
        Err(e) => Exit::NotStarted(e.to_string()),
        Ok(mut child) => wait(&mut child),
    };
    let stderr = read_start(&stderr_file);
    let _ = fs::remove_file(&stderr_file);
    (exit, stderr)
}

fn wait(child: &mut std::process::Child) -> Exit {
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return exit_of(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Exit::TimedOut;
            }
            Err(e) => return Exit::NotStarted(e.to_string()),
        }
    }
}

fn exit_of(status: std::process::ExitStatus) -> Exit {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return Exit::Signal(signal);
        }
    }
    Exit::Code(status.code().unwrap_or(-1))
}

fn read_start(path: &Path) -> String {
    use std::io::Read;
    let mut text = Vec::new();
    if let Ok(f) = fs::File::open(path) {
        let _ = f.take(STDERR_MAX).read_to_end(&mut text);
    }
    String::from_utf8_lossy(&text).into_owned()
}

fn merge(index: &Path, results_path: &Path, out: &Path, files: &[&str]) -> Result {
    let index = read_index(index)?;
    let before = read_results(results_path)?;
    let mut merged = before.clone();
    let mut taken = 0;
    for file in files {
        let (key, path) = file
            .split_once('=')
            .ok_or(format!("`{file}` is not <platform>=<results.json>"))?;
        let platform = Platform::from_key(key).ok_or(format!("`{key}` is not a platform"))?;
        let new = match read_results(Path::new(path)) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("skipped {key}: {e}");
                continue;
            }
        };
        let due: Vec<&str> = due_on(&index, &before, platform).iter().map(|a| a.id()).collect();
        let accept = |id: &str, p: Platform| {
            p == platform
                && due.contains(&id)
                && new
                    .get(id, p)
                    .zip(index.app(id))
                    .is_some_and(|(r, app)| r.describes(app))
        };
        taken += merged.merge(new.clone(), &accept);
    }
    write_results(out, &merged)?;
    let failures = failures(&index, &merged);
    let failures_file = out.with_file_name("failures.md");
    fs::write(&failures_file, failures).map_err(|e| format!("{}: {e}", failures_file.display()))?;
    println!("{taken}");
    Ok(())
}

/// The failed tests of offered releases, as a Markdown list for maintainers.
fn failures(index: &Index, results: &Results) -> String {
    let mut lines = Vec::new();
    for app in &index.apps {
        for r in results.current(app) {
            if r.outcome == Outcome::Fails {
                lines.push(format!(
                    "- **{}** {} on {}: {}",
                    app.id(),
                    r.version,
                    r.platform,
                    r.detail.as_deref().unwrap_or("no detail")
                ));
            }
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plist_string_reads_the_value_after_its_key() {
        let plist = "<dict>\n<key>CFBundleName</key>\n<string>Tool</string>\n<key>CFBundleExecutable</key>\n\t<string>tool-bin</string>\n</dict>";
        assert_eq!(plist_string(plist, "CFBundleExecutable").as_deref(), Some("tool-bin"));
        assert_eq!(plist_string(plist, "CFBundleIconFile"), None);
    }

    #[test]
    fn options_have_defaults_and_refuse_unknown_flags() {
        let o = test_options(&[]).unwrap();
        assert_eq!((o.minutes, o.only.len()), (45, 0));
        let o = test_options(&["--only", "ripgrep,bat", "--minutes", "5"]).unwrap();
        assert_eq!(o.only, ["ripgrep", "bat"]);
        assert_eq!(o.minutes, 5);
        assert!(test_options(&["--minutes"]).is_err());
        assert!(test_options(&["--fast"]).is_err());
    }

    #[test]
    fn system_installers_and_package_managers_are_not_tested() {
        let index = Index::parse(rustyard_core::registry::bundled().as_bytes()).unwrap();
        for platform in Platform::TARGETS {
            for app in &index.apps {
                if let Some(plan) = testable_plan(&index, app, platform) {
                    assert!(matches!(&plan.action, Action::Download { format, .. } if format.is_managed()));
                }
            }
        }
        let some_testable = Platform::TARGETS
            .into_iter()
            .all(|p| index.apps.iter().any(|a| testable_plan(&index, a, p).is_some()));
        assert!(some_testable, "every platform has applications to test");
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_runs_starts_and_a_missing_one_does_not() {
        let home = std::env::temp_dir().join(format!("rustyard-compat-test-{}", std::process::id()));
        assert!(start(Path::new("/bin/ls"), Os::current().unwrap(), &home).is_ok());
        let missing = start(&home.join("no-such-program"), Os::current().unwrap(), &home);
        assert!(missing.is_err());
        let _ = fs::remove_dir_all(&home);
    }
}
