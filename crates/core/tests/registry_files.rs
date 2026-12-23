use std::path::{Path, PathBuf};
use std::process::Command;

const GH: &str = r#"#!/usr/bin/env bash
step() {
  n=$(($(cat "$STORE.steps") + 1))
  echo "$n" > "$STORE.steps"
  [ "$n" -lt "$FAIL_FROM" ] || [ "$n" -gt "$FAIL_TO" ]
}
case "$1 $2" in
  "release download")
    step && [ -e "$STORE/$5" ] && cp "$STORE/$5" "$7" ;;
  "release upload")
    files=("${@:4:$#-4}")
    for f in "${files[@]}"; do
      step || exit 1
      rm -f "$STORE/$f"
    done
    for f in "${files[@]}"; do
      step || exit 1
      cp "$f" "$STORE/$f"
    done ;;
  "release view") ;;
  *) echo "unexpected: $*" >&2; exit 9 ;;
esac
"#;

const CARGO: &str = r#"#!/usr/bin/env bash
case " $* " in
  *" --bin rustyard-registry -- published-file "*) program=$REGISTRY ;;
  *" --bin rustyard-compat -- published-file "*) program=$COMPAT ;;
  *) echo "$@" > "$STORE.cargo"; exit ;;
esac
while [ "$1" != -- ]; do shift; done
shift
exec "$program" "$@"
"#;

const NEVER: (usize, usize) = (1, 0);
const ALWAYS: (usize, usize) = (1, 99);

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn shell_of(workflow: &str, name: &str) -> String {
    let file = std::fs::read_to_string(root().join(".github/workflows").join(workflow))
        .unwrap()
        .replace("\r\n", "\n");
    let step = file.split(&format!("- name: {name}\n")).nth(1).expect(name);
    let code = step.split("run: |\n").nth(1).expect("a script");
    let indent = " ".repeat(10);
    code.lines()
        .take_while(|l| l.is_empty() || l.starts_with(&indent))
        .map(|l| format!("{}\n", l.strip_prefix(&indent).unwrap_or(l)))
        .collect()
}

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

impl Release {
    fn new(tag: &str, files: &[&str]) -> Release {
        let dir = std::env::temp_dir().join(format!("rustyard-test-registry-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for sub in ["store", "bin", "work"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        for (name, text) in [("gh", GH), ("cargo", CARGO)] {
            let program = dir.join("bin").join(name);
            std::fs::write(&program, text).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        let release = Release(dir);
        for name in files {
            let old = release.0.join("store").join(name);
            match name.strip_suffix(".gz") {
                Some(plain) => {
                    let made = bash()
                        .args(["-c", "echo old | gzip -n > \"$0\""])
                        .arg(&old)
                        .status()
                        .unwrap();
                    assert!(made.success(), "{plain}");
                }
                None => std::fs::write(old, "old\n").unwrap(),
            }
        }
        release
    }

    fn run(&self, code: &str, fail: (usize, usize), env: &[(&str, &str)]) -> bool {
        let script = self.0.join("script.sh");
        std::fs::write(&script, code).unwrap();
        std::fs::write(self.0.join("store.steps"), "0").unwrap();
        let path = std::env::var_os("PATH").unwrap_or_default();
        let path = std::iter::once(self.0.join("bin")).chain(std::env::split_paths(&path));
        let out = bash()
            .arg("-e")
            .arg(&script)
            .current_dir(self.0.join("work"))
            .env("PATH", std::env::join_paths(path).unwrap())
            .env("STORE", self.0.join("store"))
            .env("REGISTRY", env!("CARGO_BIN_EXE_rustyard-registry"))
            .env("COMPAT", env!("CARGO_BIN_EXE_rustyard-compat"))
            .env("RUSTYARD_RETRY_AT_ONCE", "1")
            .env("FAIL_FROM", fail.0.to_string())
            .env("FAIL_TO", fail.1.to_string())
            .env("GITHUB_STEP_SUMMARY", self.0.join("summary"))
            .envs(env.iter().copied())
            .output()
            .expect("bash");
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(!said.contains("unexpected"), "the stand-in does not know this: {said}");
        out.status.success()
    }

    fn read(&self, file: &str) -> Option<String> {
        std::fs::read_to_string(self.0.join(file)).ok()
    }
}

const FETCH: &str =
    "cargo run -q -p rustyard-core --bin rustyard-registry -- published-file index.json previous.json\n";

#[test]
#[cfg_attr(windows, ignore = "slow with Git Bash; the workflow runs on Linux")]
fn a_published_index_is_found_after_failures_or_in_its_compressed_copy() {
    for (tag, files, fail) in [
        ("plain", &["index.json"][..], NEVER),
        ("compressed", &["index.json.gz"], NEVER),
        ("retried", &["index.json", "index.json.gz"], (1, 4)),
    ] {
        let release = Release::new(tag, files);
        assert!(release.run(FETCH, fail, &[]), "{tag}");
        assert_eq!(release.read("work/previous.json").as_deref(), Some("old\n"), "{tag}");
    }
}

#[test]
#[cfg_attr(windows, ignore = "slow with Git Bash; the workflow runs on Linux")]
fn a_build_without_the_published_files_stops_unless_it_is_the_first() {
    let build = shell_of("registry.yml", "Resolve repositories and release assets");
    let all = ["index.json", "compat.json"];
    for (tag, files, fail) in [
        ("outage", &all[..], ALWAYS),
        ("no-index", &all[1..], NEVER),
        ("no-compat", &all[..1], NEVER),
    ] {
        let release = Release::new(tag, files);
        assert!(!release.run(&build, fail, &[("FIRST_RUN", "false")]), "{tag}");
        assert_eq!(release.read("store.cargo"), None, "{tag}");
    }

    let release = Release::new("daily", &all);
    assert!(release.run(&build, NEVER, &[("FIRST_RUN", "false"), ("FULL", "true")]));
    let args = release.read("store.cargo").unwrap();
    assert!(
        args.ends_with("index.json previous.json --compat compat.json --full\n"),
        "{args}"
    );

    let release = Release::new("first", &[]);
    assert!(release.run(&build, ALWAYS, &[("FIRST_RUN", "true"), ("FULL", "false")]));
    let args = release.read("store.cargo").unwrap();
    assert!(args.ends_with("build registry index.json\n"), "{args}");
}

#[test]
#[cfg_attr(windows, ignore = "slow with Git Bash; the workflow runs on Linux")]
fn the_install_checks_stop_without_earlier_results_unless_it_is_the_first() {
    let fetch = shell_of("compat.yml", "Fetch the index and earlier results");
    let release = Release::new("results", &["index.json"]);
    assert!(!release.run(&fetch, NEVER, &[("FIRST_RUN", "false")]));
    std::fs::remove_dir_all(release.0.join("work/inputs")).unwrap();
    assert!(release.run(&fetch, NEVER, &[("FIRST_RUN", "true")]));
    assert_eq!(release.read("work/inputs/index.json").as_deref(), Some("old\n"));
}

#[test]
#[cfg_attr(windows, ignore = "slow with Git Bash; the workflow runs on Linux")]
fn an_interrupted_upload_leaves_a_copy_of_the_index() {
    let publish = shell_of("registry.yml", "Publish to the `registry` release");
    for step in 1..=6 {
        let release = Release::new(&format!("upload-{step}"), &["index.json", "index.json.gz"]);
        for name in ["index.json", "index.json.gz"] {
            std::fs::write(release.0.join("work").join(name), "new\n").unwrap();
        }
        assert!(!release.run(&publish, (step, 99), &[]), "step {step}");
        let left = ["index.json", "index.json.gz"].map(|n| release.0.join("store").join(n).exists());
        assert!(left.contains(&true), "step {step}");
    }
}
