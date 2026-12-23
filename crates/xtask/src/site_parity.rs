//! Whether the website's search ranks exactly like `rustyard search`: the front
//! page's WebAssembly, run in Node on the index and on the data the built
//! front page carries, against the command.

use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

type Result<T = ()> = std::result::Result<T, String>;

const LOADER: &str = "crates/site-web/tests/search.mjs";

const QUERIES: &[&str] = &[
    "vscode",
    "VS Code",
    "Visual Studio Code",
    "grep",
    "ls",
    "cat",
    "find",
    "tmux",
    "bash",
    "git",
    "Elasticsearch",
    "postman",
    "photoshop",
    "replace grep",
    "alternative to vscode",
    "rg",
    "terminal",
    "unofficial",
    "partly",
    "editor",
    "zed",
    "ripgrep",
    "sea",
    "",
    "x",
    "file manager",
    "fast terminal emulator",
    "PARTIAL rust",
    "  grep  ",
    "Ærlig søk ΟΔΟΣ",
    "zelij",
    "ripgerp",
    "elastisearch",
    "postmn",
    "termnal",
    "terminal file manager",
    "gpu terminal ligatures",
    "terminal with GPU-rendering, ligatures and splits",
    "editor without telemetry",
    "an alternative to grep with a gui",
    "terminal with gpu rendering and splits",
    "editor with vi mode",
    "notes app no telemetry",
    "self hosted search engine",
    "terminal without gpu",
    "sixel",
    "vi mode",
    "s3 compatible storage",
    "Vim-Keybindings",
    "editor not ai",
];

const NEED_QUERIES: &[Need] = &[
    need("", &["splits"]),
    need("", &["themes"]),
    need("", &["vim-keybindings"]),
    need("editor", &["vim-keybindings"]),
    need("terminal", &["gpu-rendering", "splits"]),
    need("terminal", &["gpu-rendering", "themes"]),
    need("editor with vi mode", &["themes"]),
    need("editor with vi mode", &["themes"]).category("development"),
    need("", &["themes"]).include_unknown(),
    need("terminal", &["splits"]).include_unknown(),
    need("terminal", &["gpu-rendering"]).include_unknown(),
    need("", &["vim-keybindings"]).category("development"),
    need("", &["plugins"]).category("terminal").include_unknown(),
    need("", &["shell-completions"]).category("terminal"),
    need("git", &["shell-completions"]).category("development"),
    need("", &["lsp"]).os_only(),
    need("", &["single-binary"]).os_only(),
    need("", &["single-binary"]).os_only().elsewhere(),
    need("", &["sandboxing"]).os_only().elsewhere(),
];

struct Need {
    q: &'static str,
    need: &'static [&'static str],
    category: &'static str,
    include_unknown: bool,
    os_only: bool,
    /// The visitor is on another system than the one picked under "Works on",
    /// which is the one the command runs on.
    elsewhere: bool,
}

const fn need(q: &'static str, need: &'static [&'static str]) -> Need {
    Need {
        q,
        need,
        category: "",
        include_unknown: false,
        os_only: false,
        elsewhere: false,
    }
}

impl Need {
    const fn category(self, category: &'static str) -> Need {
        Need { category, ..self }
    }

    const fn include_unknown(self) -> Need {
        Need {
            include_unknown: true,
            ..self
        }
    }

    const fn os_only(self) -> Need {
        Need { os_only: true, ..self }
    }

    const fn elsewhere(self) -> Need {
        Need {
            elsewhere: true,
            ..self
        }
    }

    fn label(&self) -> String {
        json!({
            "q": self.q, "need": self.need, "category": self.category,
            "includeUnknown": self.include_unknown, "osOnly": self.os_only, "elsewhere": self.elsewhere,
        })
        .to_string()
    }

    fn arguments(&self, os: &str) -> Value {
        let visitor = match (self.elsewhere, os) {
            (false, _) => os,
            (true, "macos") => "linux",
            (true, _) => "macos",
        };
        let works_on = if self.os_only { os } else { "" };
        json!([
            self.q,
            visitor,
            self.category,
            works_on,
            self.need.join(","),
            self.include_unknown
        ])
    }
}

/// `site` must be built from the same index, `registry/index.json` unless given.
pub fn run(root: &Path, rustyard: &Path, site: &Path, web: &Path, given: Option<&Path>) -> Result {
    let os = std::env::consts::OS;
    if !["macos", "linux", "windows"].contains(&os) {
        return Err(format!("unsupported platform {os}"));
    }
    let carried = root.join("registry/index.json");
    let index_file = given.unwrap_or(&carried);
    let index_text = read(index_file)?;
    let index = parse(&index_text)?;
    if given.is_some() && text(&index, "generated_at")? < text(&parse(&read(&carried)?)?, "generated_at")? {
        return Err(format!(
            "{} is older than registry/index.json, so rustyard would not read it",
            index_file.display()
        ));
    }
    let home = read(&site.join("index.html"))?;
    let page_data = search_data(&home).filter(|_| loads_search(&home)).ok_or_else(|| {
        format!(
            "{}/index.html has no search data, or does not load the search",
            site.display()
        )
    })?;
    if parse(page_data)?["generated_at"] != index["generated_at"] {
        return Err(format!(
            "{} was built from another index than {}",
            site.display(),
            index_file.display()
        ));
    }

    let known: Vec<&str> = list(&index["features"])
        .iter()
        .filter_map(|f| f["id"].as_str())
        .collect();
    let needs: Vec<&Need> = NEED_QUERIES
        .iter()
        .filter(|n| n.need.iter().all(|id| known.contains(id)))
        .collect();
    let websites = [
        ("whole index", website(root, web, &index_text, &needs, os)?),
        ("front page data", website(root, web, page_data, &needs, os)?),
    ];
    let command = Rustyard::new(rustyard, given.map(|_| index_text.as_str()))?;

    let mut failed = 0;
    for (i, q) in QUERIES.iter().enumerate() {
        let want = ranked(&command.search(&[q])?["items"], "alternative_to");
        let problems: Vec<String> = websites
            .iter()
            .filter_map(|(name, answers)| {
                difference(&want, &ranked(&answers["runs"][i], "replaces")).map(|d| format!("({name}): {d}"))
            })
            .collect();
        for problem in &problems {
            eprintln!("FAIL {q:?} {problem}");
        }
        if problems.is_empty() {
            let first = want
                .first()
                .map_or(String::new(), |w| format!(", first {}", shown(&w.0)));
            println!("ok   {q:?}: {} results{first}", want.len());
        } else {
            failed += 1;
        }
    }
    let mut need_failed = 0;
    let mut need_listed = 0;
    for (i, n) in needs.iter().enumerate() {
        let want = Wanted::ask(&command, n)?;
        let problems: Vec<String> = websites
            .iter()
            .filter_map(|(name, answers)| want.difference(&answers["finds"][i]).map(|d| format!("({name}): {d}")))
            .collect();
        for problem in &problems {
            eprintln!("FAIL need {} {problem}", n.label());
        }
        if problems.is_empty() {
            let (listed, left_out) = (want.ranked.len(), want.left_out);
            println!(
                "ok   need {}: {listed} results, {left_out} left out as unknown",
                n.label()
            );
        } else {
            need_failed += 1;
        }
        need_listed += usize::from(!want.ranked.is_empty());
    }

    let apps = list(&index["apps"]);
    println!(
        "{} of {} queries match (os={os}, {} apps, {} features)",
        QUERIES.len() - failed,
        QUERIES.len(),
        apps.len(),
        known.len()
    );
    if needs.is_empty() {
        println!("no feature searches: the index has none of their features");
    } else {
        println!(
            "{} of {} feature searches match, {need_listed} of them list apps",
            needs.len() - need_failed,
            needs.len()
        );
    }
    let claimed = apps.iter().filter(|a| !list(&a["meta"]["features"]).is_empty()).count();
    if claimed > 0 && need_listed == 0 {
        return Err(format!(
            "FAIL {claimed} apps have claims, but no feature search lists an app, so none was checked"
        ));
    }
    if failed + need_failed > 0 {
        return Err("the website's search differs from `rustyard search`".into());
    }
    Ok(())
}

/// What `rustyard search --need` finds, as the catalog should show it.
struct Wanted {
    ranked: Vec<Hit>,
    coverage: Vec<Value>,
    left_out: usize,
}

impl Wanted {
    /// The command has no category filter, so its results are narrowed to the
    /// category here, and the apps left out are counted from `--include-unknown`.
    fn ask(command: &Rustyard, n: &Need) -> Result<Wanted> {
        let need = n.need.join(",");
        let mut args = vec!["--need", &need];
        args.extend(n.os_only.then_some("--os-only"));
        args.push(n.q);
        let with_unknown = || command.search(&[&["--include-unknown"], args.as_slice()].concat());
        let listed = if n.include_unknown {
            with_unknown()?
        } else {
            command.search(&args)?
        };
        let in_category = |i: &&Value| n.category.is_empty() || i["category"] == n.category;
        let items: Vec<&Value> = list(&listed["items"]).iter().filter(in_category).collect();
        let left_out = if n.category.is_empty() {
            listed["features"]["unknown_left_out"]
                .as_u64()
                .ok_or("rustyard search does not say how many apps it left out")? as usize
        } else if n.include_unknown {
            0
        } else {
            list(&with_unknown()?["items"])
                .iter()
                .filter(in_category)
                .filter(|i| !pressed(&i["coverage"]["unknown"], n.need).is_empty())
                .count()
        };
        Ok(Wanted {
            ranked: items.iter().map(|i| hit(i, "alternative_to")).collect(),
            coverage: items.iter().map(|i| needed(&i["coverage"], n.need)).collect(),
            left_out,
        })
    }

    fn difference(&self, found: &Value) -> Option<String> {
        let mut problems = Vec::new();
        problems.extend(difference(&self.ranked, &ranked(&found["hits"], "replaces")));
        if found["unknown_left_out"] != self.left_out {
            problems.push(format!(
                "left out as unknown: rustyard {}, website {}",
                self.left_out, found["unknown_left_out"]
            ));
        }
        if problems.is_empty() {
            let hits = list(&found["hits"]);
            problems.extend(
                self.coverage
                    .iter()
                    .zip(hits)
                    .zip(&self.ranked)
                    .find_map(|((want, hit), (id, _))| {
                        (*want != hit["coverage"]).then(|| {
                            format!(
                                "coverage of {}: rustyard {want}, website {}",
                                shown(id),
                                hit["coverage"]
                            )
                        })
                    }),
            );
        }
        (!problems.is_empty()).then(|| problems.join("; "))
    }
}

/// The command's coverage also holds the features its words name; the catalog
/// speaks only of those pressed.
fn needed(coverage: &Value, need: &[&str]) -> Value {
    let states = coverage.as_object().into_iter().flatten();
    states
        .map(|(state, ids)| (state.clone(), Value::from(pressed(ids, need))))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

fn pressed(ids: &Value, need: &[&str]) -> Vec<Value> {
    let is_pressed = |id: &&Value| id.as_str().is_some_and(|id| need.contains(&id));
    list(ids).iter().filter(is_pressed).cloned().collect()
}

type Hit = (Option<Value>, Option<Value>);

fn hit(item: &Value, replaces: &str) -> Hit {
    (item.get("id").cloned(), item.get(replaces).cloned())
}

fn ranked(items: &Value, replaces: &str) -> Vec<Hit> {
    list(items).iter().map(|i| hit(i, replaces)).collect()
}

fn difference(want: &[Hit], got: &[Hit]) -> Option<String> {
    let at = (0..want.len().max(got.len())).find(|&i| want.get(i) != got.get(i))?;
    let near = |hits: &[Hit]| {
        hits.iter()
            .skip(at)
            .take(3)
            .map(|h| format!("{} {}", shown(&h.0), shown(&h.1)))
            .collect::<Vec<_>>()
    };
    Some(format!(
        "first difference at #{}\n  rustyard: {:?}\n  website:  {:?}\n  ({} vs {} results)",
        at + 1,
        near(want),
        near(got),
        want.len(),
        got.len()
    ))
}

fn shown(value: &Option<Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
        None => "missing".into(),
    }
}

fn website(root: &Path, web: &Path, data: &str, needs: &[&Need], os: &str) -> Result<Value> {
    let runs: Vec<Value> = QUERIES.iter().map(|q| json!([q, os])).collect();
    let finds: Vec<Value> = needs.iter().map(|n| n.arguments(os)).collect();
    let asked = json!({ "data": data, "runs": runs, "finds": finds }).to_string();
    let mut node = Command::new("node")
        .arg(root.join(LOADER))
        .arg(web)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("node: {e}"))?;
    let sent = node.stdin.take().map(|mut stdin| stdin.write_all(asked.as_bytes()));
    let out = node.wait_with_output().map_err(|e| format!("node: {e}"))?;
    if !out.status.success() {
        return Err(format!("the website's search did not run: {}", out.status));
    }
    sent.transpose().map_err(|e| format!("node: {e}"))?;
    let answers: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("the website's answers: {e}"))?;
    let runs = list(&answers["runs"]).iter().filter(|a| a.is_array()).count();
    let finds = list(&answers["finds"]).iter().filter(|a| a["hits"].is_array()).count();
    let counts = [runs, finds];
    if counts == [QUERIES.len(), needs.len()] {
        Ok(answers)
    } else {
        Err(format!("the website answered {counts:?} searches"))
    }
}

/// The command with a home of its own: empty for the index it carries, else
/// with the given index as its cached one. It reads a cached index only when
/// that is not older than the one it carries.
struct Rustyard<'a> {
    program: &'a Path,
    home: PathBuf,
}

impl Rustyard<'_> {
    fn new<'a>(program: &'a Path, index: Option<&str>) -> Result<Rustyard<'a>> {
        let temp = std::env::var_os("RUNNER_TEMP").map_or_else(std::env::temp_dir, PathBuf::from);
        let home = temp.join(format!("rustyard-parity-{}", std::process::id()));
        let failed = |e: std::io::Error| format!("{}: {e}", home.display());
        std::fs::create_dir(&home).map_err(failed)?;
        let command = Rustyard {
            program,
            home: home.clone(),
        };
        if let Some(index) = index {
            let cache = home.join("cache");
            std::fs::create_dir(&cache)
                .and_then(|()| std::fs::write(cache.join("index.json"), index))
                .map_err(failed)?;
        }
        Ok(command)
    }

    fn search(&self, args: &[&str]) -> Result<Value> {
        let out = Command::new(self.program)
            .args(["search", "--json"])
            .args(args)
            .env("RUSTYARD_HOME", &self.home)
            .stderr(Stdio::inherit())
            .output()
            .map_err(|e| format!("{}: {e}", self.program.display()))?;
        if !out.status.success() {
            return Err(format!("rustyard search {args:?}: {}", out.status));
        }
        let found: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("rustyard search {args:?}: {e}"))?;
        if found["items"].is_array() {
            Ok(found)
        } else {
            Err(format!("rustyard search {args:?} lists no items"))
        }
    }
}

impl Drop for Rustyard<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

fn search_data(home: &str) -> Option<&str> {
    let (_, rest) = home.split_once(r#"<script type="application/json" id="search-data">"#)?;
    rest.split_once("</script>").map(|(data, _)| data)
}

fn loads_search(home: &str) -> bool {
    home.split(r#"<script type="module" src="/home.js?v="#)
        .skip(1)
        .any(|rest| {
            let end = rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
            end.len() < rest.len() && end.starts_with(r#""></script>"#)
        })
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key].as_str().ok_or_else(|| format!("the index has no {key}"))
}

fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn parse(text: &str) -> Result<Value> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hits(ids: &[&str]) -> Vec<Hit> {
        ids.iter()
            .map(|id| hit(&json!({ "id": id, "replaces": null }), "replaces"))
            .collect()
    }

    #[test]
    fn order_length_and_what_an_app_replaces_all_count() {
        assert_eq!(difference(&hits(&["a", "b"]), &hits(&["a", "b"])), None);
        assert!(
            difference(&hits(&["a", "b"]), &hits(&["b", "a"]))
                .unwrap()
                .contains("#1")
        );
        assert!(difference(&hits(&["a"]), &hits(&["a", "b"])).unwrap().contains("#2"));
        let missing = vec![hit(&json!({ "id": "a" }), "replaces")];
        assert!(difference(&hits(&["a"]), &missing).is_some());
    }

    #[test]
    fn a_feature_search_also_compares_coverage_and_what_is_left_out() {
        let want = Wanted {
            ranked: hits(&["a"]),
            coverage: vec![json!({ "yes": ["splits"], "unknown": [] })],
            left_out: 2,
        };
        let found = |splits: &[&str], left_out: u64| {
            json!({
                "hits": [{ "id": "a", "replaces": null, "coverage": { "yes": splits, "unknown": [] } }],
                "unknown_left_out": left_out,
            })
        };
        assert_eq!(want.difference(&found(&["splits"], 2)), None);
        assert!(want.difference(&found(&["splits"], 1)).unwrap().contains("left out"));
        assert!(want.difference(&found(&[], 2)).unwrap().contains("coverage of a"));
    }

    #[test]
    fn the_front_page_must_carry_data_and_load_the_search() {
        let page = r#"<script type="application/json" id="search-data">{}</script><script type="module" src="/home.js?v=a1"></script>"#;
        assert_eq!(search_data(page), Some("{}"));
        assert!(loads_search(page));
        assert!(!loads_search(&page.replace("a1", "")));
    }
}
