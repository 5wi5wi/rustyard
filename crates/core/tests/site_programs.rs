//! The logo or letter beside each program on /alternatives/, checked on the
//! website as `rustyard-site` writes it, and the records in site/programs/
//! that say each logo may be shown.

use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// Logos are shown at 44 CSS pixels, so twice that is the most they need.
const MAX_SIDE: u32 = 88;

/// What the tests need of the generated site, read before its folder is removed.
struct Site {
    /// alternatives/index.html.
    page: String,
    /// The programs with a page of their own, by id.
    programs: BTreeSet<String>,
    /// The files in icons/programs/.
    icons: BTreeMap<String, Vec<u8>>,
    /// Each program's name in the index, by id.
    names: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Logos {
    logo: Vec<Logo>,
}

#[derive(Deserialize)]
struct Logo {
    id: String,
    author: String,
    license: String,
    license_url: String,
    source: String,
    statement: String,
}

fn repo(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)
}

fn site() -> &'static Site {
    static SITE: OnceLock<Site> = OnceLock::new();
    SITE.get_or_init(|| {
        let mut index: Value = serde_json::from_slice(&std::fs::read(repo("registry/index.json")).unwrap()).unwrap();
        // Without app logos the generator has nothing to download.
        for app in index["apps"].as_array_mut().unwrap() {
            app["meta"].as_object_mut().unwrap().remove("icon");
        }
        let dir = std::env::temp_dir().join(format!("rustyard-site-programs-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let (json, out) = (dir.join("index.json"), dir.join("site"));
        std::fs::write(&json, index.to_string()).unwrap();
        let run = Command::new(env!("CARGO_BIN_EXE_rustyard-site"))
            .args([&json, &out])
            .output();
        let page = std::fs::read_to_string(out.join("alternatives/index.html"));
        let programs = entries(&out.join("alternatives"))
            .into_iter()
            .filter(|p| p.is_dir())
            .map(|p| file_name(&p))
            .collect();
        let icons = entries(&out.join("icons/programs"))
            .into_iter()
            .map(|p| (file_name(&p), std::fs::read(&p).unwrap()))
            .collect();
        std::fs::remove_dir_all(&dir).ok();

        let run = run.unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let names = index["incumbents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| (string(&i["id"]), string(&i["name"])))
            .collect();
        Site {
            page: page.unwrap(),
            programs,
            icons,
            names,
        }
    })
}

fn string(v: &Value) -> String {
    v.as_str().unwrap().to_string()
}

/// What is in a folder; nothing when there is no such folder.
fn entries(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|d| d.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default()
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap().to_str().unwrap().to_string()
}

/// The ids of the PNGs in site/programs/, sorted.
fn logo_files() -> Vec<String> {
    let mut ids: Vec<String> = entries(&repo("site/programs"))
        .iter()
        .filter_map(|p| file_name(p).strip_suffix(".png").map(String::from))
        .collect();
    ids.sort();
    ids
}

/// The entries of site/programs/logos.toml.
fn logos() -> Vec<Logo> {
    let text = std::fs::read_to_string(repo("site/programs/logos.toml")).unwrap();
    toml::from_str::<Logos>(&text).unwrap().logo
}

/// The entries of the logos on the page. One for a program the index has no
/// alternative for is not shown.
fn shown_logos() -> Vec<Logo> {
    let shown: Vec<Logo> = logos()
        .into_iter()
        .filter(|l| site().programs.contains(&l.id))
        .collect();
    assert!(!shown.is_empty(), "no logo belongs to a program on the page");
    shown
}

/// The page's lists of programs, and the rest of its main part: without the
/// footer, which has a "Not affiliated" of its own.
fn split_page() -> (Vec<&'static str>, String) {
    let (_, main) = site().page.split_once("<main").unwrap();
    let (main, _) = main.split_once("</main>").unwrap();
    let mut parts = main.split(r#"<ul class="programs">"#);
    let mut rest = parts.next().unwrap().to_string();
    let mut lists = Vec::new();
    for part in parts {
        let (list, after) = part.split_once("</ul>").unwrap();
        lists.push(list);
        rest.push_str(after);
    }
    (lists, rest)
}

/// Each program entry on the page: its id and HTML.
fn program_entries() -> Vec<(&'static str, &'static str)> {
    let (lists, _) = split_page();
    lists
        .iter()
        .flat_map(|list| list.split("<li>").skip(1))
        .map(|entry| {
            let link = entry.strip_prefix(r#"<a href="/alternatives/"#);
            let id = link.and_then(|l| l.split_once("/\""));
            (id.unwrap_or_else(|| panic!("not a program entry: {entry}")).0, entry)
        })
        .collect()
}

/// Each tag, without its brackets, and the text up to the next one.
fn tags(html: &str) -> impl Iterator<Item = (&str, &str)> {
    html.split('<').skip(1).filter_map(|t| t.split_once('>'))
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let (_, value) = tag.split_once(&format!(" {name}=\""))?;
    Some(value.split_once('"')?.0)
}

/// The elements with class `tile`: each one's tag and text.
fn tiles(html: &str) -> Vec<(&str, &str)> {
    tags(html)
        .filter(|(tag, _)| attr(tag, "class").is_some_and(|c| c.split_whitespace().any(|c| c == "tile")))
        .collect()
}

/// The text of each link to `url`.
fn links_to<'a>(html: &'a str, url: &str) -> Vec<&'a str> {
    let url = esc(url);
    tags(html)
        .filter(|(tag, _)| tag.starts_with("a ") && attr(tag, "href") == Some(url.as_str()))
        .map(|(_, text)| text)
        .collect()
}

/// `html` without its tags.
fn text_of(html: &str) -> String {
    let texts: Vec<&str> = tags(html).map(|(_, text)| text).collect();
    texts.join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn contains_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        let (before, after) = (&text[..at], &text[at + word.len()..]);
        !before.ends_with(char::is_alphanumeric) && !after.starts_with(char::is_alphanumeric)
    })
}

/// As the generator escapes text.
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Width and height of a PNG; any other format fails.
fn png_size(name: &str, bytes: &[u8]) -> (u32, u32) {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .unwrap_or_else(|e| panic!("{name} is not a PNG: {e}"));
    (img.width(), img.height())
}

#[test]
fn every_program_has_exactly_one_tile() {
    let entries = program_entries();
    let ids: BTreeSet<String> = entries.iter().map(|(id, _)| id.to_string()).collect();
    assert_eq!(ids.len(), entries.len(), "a program is listed twice");
    assert_eq!(ids, site().programs, "the list and the program pages differ");
    for (id, entry) in entries {
        assert_eq!(tiles(entry).len(), 1, "{id}: {entry}");
    }
}

#[test]
fn a_program_with_a_logo_shows_it_from_the_site() {
    let files = logo_files();
    let with_logo: Vec<_> = program_entries()
        .into_iter()
        .filter(|(id, _)| files.iter().any(|f| f == id))
        .collect();
    assert!(!with_logo.is_empty(), "no logo belongs to a program on the page");
    for (id, entry) in with_logo {
        let found = tiles(entry);
        let Some((tag, _)) = found.first().filter(|(tag, _)| tag.starts_with("img ")) else {
            panic!("{id} has a logo but no <img class=\"tile\">: {entry}");
        };
        let src = attr(tag, "src").unwrap_or_default();
        let version = src.strip_prefix(&format!("/icons/programs/{id}.png?v="));
        assert!(
            version.is_some_and(|v| v.len() == 10 && v.chars().all(|c| c.is_ascii_hexdigit())),
            "{id}: {src}"
        );
        for side in ["width", "height"] {
            let pixels = attr(tag, side).and_then(|v| v.parse::<u32>().ok());
            assert!(pixels.is_some_and(|n| n > 0), "{id} has no {side}: {tag}");
        }
        assert_eq!(attr(tag, "loading"), Some("lazy"), "{id}: {tag}");
        // The name is beside the logo, so a screen reader would say it twice.
        assert_eq!(attr(tag, "alt"), Some(""), "{id}: {tag}");
        assert!(text_of(entry).contains(&esc(&site().names[id])), "{id}: {entry}");
    }
}

#[test]
fn a_program_without_a_logo_shows_its_first_letter() {
    let files = logo_files();
    let without: Vec<_> = program_entries()
        .into_iter()
        .filter(|(id, _)| !files.iter().any(|f| f == id))
        .collect();
    assert!(!without.is_empty(), "every program on the page has a logo");
    for (id, entry) in without {
        let name = &site().names[id];
        let first = name.chars().find(|c| c.is_alphanumeric()).unwrap();
        let letter: String = first.to_uppercase().collect();
        let found = tiles(entry);
        let Some((tag, text)) = found.first().filter(|(tag, _)| tag.starts_with("span ")) else {
            panic!("{id} has no logo and no <span class=\"tile\">: {entry}");
        };
        assert_eq!(attr(tag, "aria-hidden"), Some("true"), "{id}: {tag}");
        assert_eq!(*text, letter, "{id} is named {name}");
    }
}

#[test]
fn served_logos_are_small_pngs_with_their_own_proportions() {
    for logo in shown_logos() {
        let name = format!("{}.png", logo.id);
        let served = site().icons.get(&name);
        let served = served.unwrap_or_else(|| panic!("icons/programs/{name} is not served"));
        let (width, height) = png_size(&name, served);
        assert!(width <= MAX_SIDE && height <= MAX_SIDE, "{name} is {width}x{height}");

        let original = std::fs::read(repo("site/programs").join(&name)).unwrap();
        let (w, h) = png_size(&name, &original);
        // From the longer side, where rounding moves the other least.
        let (long, short, from_long, from_short) = if w >= h {
            (width, height, w, h)
        } else {
            (height, width, h, w)
        };
        let expected = f64::from(long) * f64::from(from_short) / f64::from(from_long);
        assert!(
            (f64::from(short) - expected).abs() <= 1.0,
            "{name} is {width}x{height}, from {w}x{h}"
        );
    }
}

#[test]
fn the_page_loads_nothing_from_elsewhere() {
    let page = &site().page;
    assert!(!page.contains("src=\"http"), "a picture from another site");
    // Not true only because there are no pictures yet.
    assert!(page.contains("src=\"/icons/programs/"), "no program logo on the page");
}

#[test]
fn every_logo_file_has_one_complete_record() {
    let logos = logos();
    let mut ids: Vec<&str> = logos.iter().map(|l| l.id.as_str()).collect();
    ids.sort();
    assert_eq!(ids, logo_files(), "logos.toml (left) and the PNGs (right)");

    let incumbents = std::fs::read_to_string(repo("registry/incumbents.toml")).unwrap();
    let incumbents: toml::Table = toml::from_str(&incumbents).unwrap();
    let programs: BTreeSet<&str> = incumbents["incumbent"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    for l in &logos {
        assert!(programs.contains(l.id.as_str()), "{} is not a program", l.id);
        for text in [&l.author, &l.license] {
            assert!(!text.trim().is_empty(), "{} has an empty field", l.id);
        }
        for url in [&l.license_url, &l.source, &l.statement] {
            let host = url.strip_prefix("https://");
            assert!(host.is_some_and(|h| !h.trim().is_empty()), "{}: {url:?}", l.id);
        }
    }
}

#[test]
fn the_page_says_once_whose_the_logos_are() {
    let (_, rest) = split_page();
    let text = text_of(&rest).replace("&#39;", "'").replace('’', "'").to_lowercase();
    assert_eq!(text.matches("belong to their owners").count(), 1, "{text}");
    let not_affiliated = text.matches("not affiliated").count() + text.matches("isn't affiliated").count();
    assert_eq!(not_affiliated, 1, "{text}");
}

#[test]
fn every_shown_logo_is_credited() {
    let (_, rest) = split_page();
    let shown = shown_logos();
    // Some authors and licences name the program ("the jq project"), which
    // is not the program's own name in its credit.
    let mut names = text_of(&rest);
    for l in &shown {
        names = names.replace(&esc(&l.author), "|").replace(&esc(&l.license), "|");
    }
    for l in &shown {
        let name = &site().names[&l.id];
        assert!(contains_word(&names, &esc(name)), "{name} is not in the credits");
        assert!(rest.contains(&esc(&l.author)), "{name}: no author {}", l.author);
        let licence = links_to(&rest, &l.license_url);
        assert!(
            licence.iter().any(|text| text.contains(&esc(&l.license))),
            "{name}: {} does not link to {}",
            l.license,
            l.license_url
        );
        let source = links_to(&rest, &l.source);
        assert!(!source.is_empty(), "{name}: no link to {}", l.source);
    }
}

#[test]
fn licence_texts_travel_with_the_logos() {
    let served = site().icons.get("NOTICES.txt").expect("NOTICES.txt is not served");
    let written = std::fs::read(repo("site/programs/NOTICES.txt")).unwrap();
    assert!(*served == written, "the served NOTICES.txt differs from site/programs/");

    let linked = tags(&site().page)
        .filter(|(tag, _)| tag.starts_with("a "))
        .filter_map(|(tag, _)| attr(tag, "href"))
        .any(|href| href.split('?').next() == Some("/icons/programs/NOTICES.txt"));
    assert!(linked, "the page does not link to NOTICES.txt");

    let notices = String::from_utf8(written).unwrap();
    for l in logos().iter().filter(|l| ["MIT", "ISC"].contains(&l.license.as_str())) {
        let heading = format!("== {}", l.id);
        let mut section = notices
            .lines()
            .skip_while(|line| *line != heading)
            .skip(1)
            .take_while(|line| !line.starts_with("== "));
        assert!(
            section.any(|line| !line.trim().is_empty()),
            "{}: no licence text under \"{heading}\"",
            l.id
        );
    }
}
