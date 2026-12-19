//! The star history in .github/workflows/site.yml: GitHub gives no second copy
//! of it, so no failure may leave the registry release without one. Runs the
//! workflow's own shell code with a stand-in for `gh`. Nothing reaches GitHub.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Keeps the release's files in `$STORE`. Its steps are numbered over a run:
/// a download, a question to the API, a delete and an upload each count. Step
/// `$FAIL` fails, and with `$OUTAGE` every later one too. A failed upload may
/// leave an empty file, as GitHub's can.
const GH: &str = r#"#!/usr/bin/env bash
step() {
  local n=$(($(cat "$STORE.steps") + 1))
  echo "$n" > "$STORE.steps"
  if [ "$n" = "$FAIL" ] || { [ -n "$OUTAGE" ] && [ "$n" -gt "$FAIL" ]; }; then
    echo "HTTP 503 at step $n: $1" >&2
    return 1
  fi
}
case "$1 $2" in
  "release download")
    [ "$3 $4 $6" = "registry -p -O" ] || { echo "unexpected: $*" >&2; exit 9; }
    if [ -e "$7" ] && [ "$8" != --clobber ]; then echo "$7 already exists" >&2; exit 1; fi
    step "download $5" || exit 1
    [ -e "$STORE/$5" ] || { echo "no assets match the file pattern" >&2; exit 1; }
    cp "$STORE/$5" "$7" ;;
  "release upload")
    [ "$3 $5" = "registry --clobber" ] || { echo "unexpected: $*" >&2; exit 9; }
    if [ -e "$STORE/$4" ]; then
      step "delete $4" || exit 1
      rm "$STORE/$4"
    fi
    if ! step "upload $4"; then
      [ -z "$EMPTY" ] || : > "$STORE/$4"
      exit 1
    fi
    cp "$4" "$STORE/$4" ;;
  "api repos/"*)
    step "count" || exit 1
    echo "$COUNT" ;;
  *) echo "unexpected: $*" >&2; exit 9 ;;
esac
"#;

/// More steps than any run takes.
const STEPS: usize = 12;

fn workflow() -> String {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows/site.yml");
    std::fs::read_to_string(file).unwrap().replace("\r\n", "\n")
}

/// The shell code of the step called `name`.
fn shell_of(name: &str) -> String {
    let file = workflow();
    let step = file.split(&format!("- name: {name}\n")).nth(1).expect(name);
    let code = step.split("run: |\n").nth(1).expect("a script");
    let indent = " ".repeat(10);
    code.lines()
        .take_while(|l| l.is_empty() || l.starts_with(&indent))
        .map(|l| format!("{}\n", l.strip_prefix(&indent).unwrap_or(l)))
        .collect()
}

/// How `build` gets the star times, from its longer script.
fn reads_stars() -> String {
    let code = shell_of("Build the pages");
    let count = code.find("RUSTYARD_STARS=").expect("the star count");
    let from = count + code[count..].find('\n').expect("a line") + 1;
    let to = code.find("RUSTYARD_STAR_TIMES=").expect("the star times");
    code[from..to].to_string()
}

/// Git's own on Windows, where `bash` alone can be WSL's.
fn bash() -> Command {
    Command::new(if cfg!(windows) {
        r"C:\Program Files\Git\bin\bash.exe"
    } else {
        "bash"
    })
}

struct Release(PathBuf);

impl Drop for Release {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Failure {
    step: usize,
    outage: bool,
    empty: bool,
}

impl Release {
    fn new(tag: &str, files: &[(&str, &str)]) -> Release {
        let dir = std::env::temp_dir().join(format!("rustyard-test-stars-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for sub in ["store", "bin"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        for (name, text) in files {
            std::fs::write(dir.join("store").join(name), text).unwrap();
        }
        let gh = dir.join("bin").join("gh");
        std::fs::write(&gh, GH).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        Release(dir)
    }

    /// Runs `code` as GitHub does, in an empty folder: whether it worked, the
    /// steps it took, the stars.txt it left there and what it said.
    fn run(&self, code: &str, count: usize, failure: Failure) -> (bool, usize, String, String) {
        let work = self.0.join("work");
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).unwrap();
        let script = self.0.join("script.sh");
        std::fs::write(&script, code).unwrap();
        let steps = self.0.join("store.steps");
        std::fs::write(&steps, "0").unwrap();
        let path = std::env::var_os("PATH").unwrap_or_default();
        let path = std::iter::once(self.0.join("bin")).chain(std::env::split_paths(&path));
        let flag = |on: bool| if on { "1" } else { "" };
        let out = bash()
            .arg("-e")
            .arg(&script)
            .current_dir(&work)
            .env("PATH", std::env::join_paths(path).unwrap())
            .env("STORE", self.0.join("store"))
            .env("GH_REPO", "test/none")
            .env("COUNT", count.to_string())
            .env("FAIL", failure.step.to_string())
            .env("OUTAGE", flag(failure.outage))
            .env("EMPTY", flag(failure.empty))
            .output()
            .expect("bash");
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!said.contains("unexpected"), "the stand-in does not know this: {said}");
        let taken = std::fs::read_to_string(steps).unwrap().trim().parse().unwrap();
        let stars = std::fs::read_to_string(work.join("stars.txt")).unwrap_or_default();
        (out.status.success(), taken, stars, said)
    }
}

fn times(n: usize) -> String {
    (1..=n).map(|i| format!("2026-01-{i:02}T00:00:00Z\n")).collect()
}

/// Whether `stars` is a whole history that keeps every time it may keep.
fn is_history(stars: &str, had: usize, count: usize) -> bool {
    let kept = times(had.min(count));
    let n = stars.lines().count();
    stars.starts_with(&kept) && (stars == times(had) || n == count)
}

/// Five stars are known. Whatever fails, the website's build can still read
/// them, and the next run brings stars.txt up to date by itself.
#[test]
#[cfg_attr(windows, ignore = "minutes with Git Bash; the workflow runs on Linux")]
fn no_failure_loses_the_star_history() {
    let (update, read) = (shell_of("Add new stars to the star history"), reads_stars());
    let old = times(5);
    let starts: [(&str, &[(&str, &str)]); 4] = [
        ("no copy yet", &[("stars.txt", &old)]),
        ("both", &[("stars.txt", &old), ("stars-copy.txt", &old)]),
        ("only the copy", &[("stars-copy.txt", &old)]),
        ("an empty stars.txt", &[("stars.txt", ""), ("stars-copy.txt", &old)]),
    ];
    let check = |tag: &str, start: &str, files: &[(&str, &str)], count: usize| {
        for (outage, empty) in [(false, false), (false, true), (true, false)] {
            for step in 0..=STEPS {
                let case = format!("{start}, {count} stars, step {step} fails, outage: {outage}, empty: {empty}");
                let release = Release::new(tag, files);
                let failure = Failure { step, outage, empty };
                // Step 0 is none, so an outage then is one from the start.
                let (worked, taken, _, said) = release.run(&update, count, failure);
                assert!(worked || step > 0 || outage, "{case}: {said}");

                let (_, _, stars, log) = release.run(&read, count, Failure::default());
                assert!(
                    is_history(&stars, 5, count),
                    "{case}: {said}\nbuild read {stars:?}: {log}"
                );

                let (worked, _, _, again) = release.run(&update, count, Failure::default());
                assert!(worked, "{case}: {said}\nthe next run: {again}");
                let stars = std::fs::read_to_string(release.0.join("store/stars.txt")).unwrap_or_default();
                assert_eq!(stars.lines().count(), count, "{case}: {said}\nthe next run: {again}");
                assert!(is_history(&stars, 5, count), "{case}: {stars}");
                assert!(taken < STEPS, "{case}: raise STEPS");
                if step > taken {
                    break;
                }
            }
        }
    };
    std::thread::scope(|s| {
        for (i, (start, files)) in starts.iter().enumerate() {
            for count in [7, 3] {
                let check = &check;
                s.spawn(move || check(&format!("{i}-{count}"), start, files, count));
            }
        }
    });
}

/// `build` reads the copy too when only the download of stars.txt fails.
#[test]
#[cfg_attr(windows, ignore = "slow with Git Bash; the workflow runs on Linux")]
fn the_build_goes_on_without_any_star_history() {
    let read = reads_stars();
    let release = Release::new("read", &[("stars.txt", &times(5)), ("stars-copy.txt", &times(5))]);
    let failed = |step, outage| Failure {
        step,
        outage,
        ..Failure::default()
    };
    let (worked, _, stars, said) = release.run(&read, 5, failed(1, false));
    assert!(worked && stars == times(5), "{said}");
    let (worked, _, stars, said) = release.run(&read, 5, failed(1, true));
    assert!(worked && stars.is_empty() && said.contains("::warning::"), "{said}");
}
