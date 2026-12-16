//! Writes the website (rustyard.store) from the registry index: a searchable
//! front page, a page per application and a page per program it can replace.
//! Plain files, so any static host can serve them.
//!
//!   rustyard-site <index.json> <out-dir>

use rustyard_core::assets::{self, Filter, Format, Resolution};
use rustyard_core::manifest::{Kind, Relation, Source};
use rustyard_core::platform::{Arch, Os, Platform};
use rustyard_core::registry::{App, Incumbent, Index, normalize};
use rustyard_core::version;
use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::Path;
use std::process::ExitCode;

const SITE: &str = "https://rustyard.store";
const REPO: &str = "https://github.com/rustyardorg/rustyard";
const SAFETY: &str = "Rustyard checks where software comes from, not what it does. Being open source or written in Rust does not make software safe.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [index, out] = args.as_slice() else {
        eprintln!("usage: rustyard-site <index.json> <out-dir>");
        return ExitCode::FAILURE;
    };
    match build(Path::new(index), Path::new(out)) {
        Ok(n) => {
            println!("wrote {n} pages to {out}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn build(index: &Path, out: &Path) -> rustyard_core::Result<usize> {
    let index = Index::parse(&std::fs::read(index)?)?;
    let pages = pages(&index);
    for (path, html) in &pages {
        let dir = out.join(path);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("index.html"), html)?;
    }
    let mut map = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    for (path, _) in &pages {
        let _ = writeln!(map, "<url><loc>{SITE}/{path}</loc></url>");
    }
    map.push_str("</urlset>\n");
    let files: [(&str, &[u8]); 7] = [
        ("sitemap.xml", map.as_bytes()),
        (
            "robots.txt",
            b"User-agent: *\nAllow: /\nSitemap: https://rustyard.store/sitemap.xml\n",
        ),
        ("404.html", NOT_FOUND.as_bytes()),
        ("style.css", include_bytes!("../../../../site/style.css")),
        ("site.js", include_bytes!("../../../../site/site.js")),
        ("logo.png", include_bytes!("../../../rustyard/assets/logo-256.png")),
        ("favicon.png", include_bytes!("../../../rustyard/assets/logo-64.png")),
    ];
    for (name, bytes) in files {
        std::fs::write(out.join(name), bytes)?;
    }
    Ok(pages.len())
}

const NOT_FOUND: &str = "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Not found · Rustyard</title>\
<link rel=\"stylesheet\" href=\"/style.css\"><main><h1>Nothing here.</h1><p><a href=\"/\">Search all applications</a></p></main></html>\n";

/// Text for HTML, including attribute values. Descriptions come from other
/// people's repositories.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn stars(n: u64) -> String {
    if n >= 1000 {
        format!("{:.1}k", n as f64 / 1000.0)
    } else {
        n.to_string()
    }
}

fn layout(title: &str, description: &str, path: &str, body: &str) -> String {
    let (title, description) = (esc(title), esc(description));
    format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'self'; script-src 'self'; img-src 'self' https:; base-uri 'none'; form-action 'self'">
<meta name="referrer" content="no-referrer">
<title>{title}</title>
<meta name="description" content="{description}">
<link rel="canonical" href="{SITE}/{path}">
<meta property="og:title" content="{title}">
<meta property="og:description" content="{description}">
<meta property="og:type" content="website">
<meta property="og:url" content="{SITE}/{path}">
<meta property="og:image" content="{SITE}/logo.png">
<link rel="icon" href="/favicon.png">
<link rel="stylesheet" href="/style.css">
<script src="/site.js" defer></script>
</head>
<body>
<header>
<a class="brand" href="/"><img src="/favicon.png" width="34" height="34" alt=""><span>rustyard</span></a>
<nav><a href="/#apps">Apps</a><a href="{REPO}">GitHub</a><a class="button" href="/get/">Get Rustyard</a></nav>
</header>
<main>
{body}</main>
<footer>
<p>{SAFETY}</p>
<p>No accounts, cookies or tracking. <a href="{REPO}/blob/main/CONTRIBUTING.md">Add an application</a></p>
</footer>
</body>
</html>
"##
    )
}

fn tile(app: &App) -> String {
    match app.meta.icon.as_deref().filter(|u| u.starts_with("https://")) {
        Some(url) => format!(
            r#"<img class="tile" src="{}" width="44" height="44" alt="" loading="lazy">"#,
            esc(url)
        ),
        None => {
            let letter: String = app
                .manifest
                .name
                .chars()
                .find(|c| c.is_alphanumeric())
                .map(|c| c.to_uppercase().collect())
                .unwrap_or_default();
            format!(r#"<span class="tile" aria-hidden="true">{}</span>"#, esc(&letter))
        }
    }
}

/// What an application replaces, by display name.
fn replaces(index: &Index, app: &App) -> Vec<String> {
    app.manifest
        .alternatives_to
        .iter()
        .map(|a| index.incumbent_name(a.name()).to_string())
        .collect()
}

fn card(index: &Index, app: &App) -> String {
    let old = replaces(index, app);
    // Everything someone might type: the name, and what it replaces.
    let mut words: BTreeSet<String> = BTreeSet::from([normalize(&app.manifest.name), normalize(app.id())]);
    let mut olds: BTreeSet<String> = BTreeSet::new();
    for alt in &app.manifest.alternatives_to {
        olds.insert(normalize(alt.name()));
        if let Some(i) = index.incumbent(alt.name()) {
            olds.insert(normalize(&i.name));
            olds.extend(i.aliases.iter().map(|a| normalize(a)));
        }
    }
    words.extend(app.manifest.binaries.iter().map(|b| normalize(b)));
    let join = |s: BTreeSet<String>| s.into_iter().collect::<Vec<_>>().join(" ");
    format!(
        r#"<a class="card" href="/apps/{id}/" data-names="{names}" data-old="{olds}" data-category="{category}">{tile}<span class="what">{old}<strong>{name}</strong><span class="about">{about}</span></span><span class="stars" title="GitHub stars"><span aria-hidden="true">★</span> {stars}<span class="sr"> GitHub stars</span></span></a>
"#,
        id = esc(app.id()),
        names = esc(&join(words)),
        olds = esc(&join(olds)),
        category = esc(app.manifest.category.as_deref().unwrap_or("")),
        tile = tile(app),
        old = if old.is_empty() {
            String::new()
        } else {
            format!("<s>{}</s>", esc(&old.join(", ")))
        },
        name = esc(&app.manifest.name),
        about = esc(app.description()),
        stars = stars(app.meta.stars),
    )
}

fn home(index: &Index) -> String {
    let mut apps: Vec<&App> = index.apps.iter().collect();
    apps.sort_by_key(|a| std::cmp::Reverse(a.meta.stars));
    let categories: BTreeSet<&str> = apps.iter().filter_map(|a| a.manifest.category.as_deref()).collect();
    let mut body = format!(
        r#"<section class="hero">
<h1>There’s a Rust alternative for that.</h1>
<form role="search" action="/" method="get">
<label for="q">What do you want to replace?</label>
<input id="q" name="q" type="search" placeholder="VS Code, grep, tmux, Elasticsearch…" autocomplete="off" autofocus>
</form>
</section>
<section id="apps">
<div class="bar"><h2 id="count" aria-live="polite">{n} applications</h2><div class="chips"><button type="button" data-category="" aria-pressed="true">All</button>"#,
        n = apps.len()
    );
    for c in categories {
        let _ = write!(
            body,
            r#"<button type="button" data-category="{0}" aria-pressed="false">{0}</button>"#,
            esc(c)
        );
    }
    body.push_str("</div></div>\n<div class=\"grid\" id=\"grid\">\n");
    for a in apps {
        body.push_str(&card(index, a));
    }
    let _ = write!(
        body,
        r#"</div>
<p id="none" hidden>Nothing found. Try what the software does or <a href="{REPO}/issues/new">suggest an application</a>.</p>
</section>
"#
    );
    layout(
        "Rustyard: there’s a Rust alternative for that",
        "Search for a program you use and find the alternative written in Rust. Free, open source, no accounts.",
        "",
        &body,
    )
}

fn relation_badge(r: Relation) -> String {
    format!(r#"<span class="badge">{}</span>"#, esc(r.label()))
}

/// The file to hand someone on `platform`: something that opens with a
/// double click if the project publishes it, else what Rustyard would pick.
fn download(app: &App, platform: Platform) -> Option<String> {
    let files = &app.meta.assets;
    let pick = |filter: Filter<'_>| match assets::resolve(files, platform, filter) {
        Resolution::Selected { asset, .. } => Some(asset.url.clone()),
        _ => None,
    };
    if let Some(o) = app.manifest.install.get(&platform.os) {
        return match o.source().ok()? {
            Source::Release(format) => pick(Filter {
                pattern: o.asset_pattern.as_deref(),
                arches: &o.arches,
                format,
                ..Filter::default()
            }),
            Source::Url(_) => o.url.clone(),
            Source::Package(_) => None,
        };
    }
    let easy: &[Format] = match platform.os {
        Os::Windows => &[Format::Installer, Format::Msi],
        Os::Macos => &[Format::Dmg, Format::Pkg],
        Os::Linux => &[Format::AppImage],
    };
    easy.iter()
        .find_map(|f| {
            pick(Filter {
                format: Some(*f),
                ..Filter::default()
            })
        })
        .or_else(|| pick(Filter::default()))
}

/// What the other computers of a system are called, for the small links.
fn system_name(p: Platform) -> &'static str {
    match (p.os, p.arch) {
        (Os::Windows, Arch::Aarch64) => "Windows on ARM",
        (Os::Windows, _) => "Windows",
        (Os::Macos, Arch::Aarch64) => "Mac",
        (Os::Macos, _) => "older Mac (Intel)",
        (Os::Linux, Arch::Aarch64) => "Linux on ARM",
        (Os::Linux, _) => "Linux",
    }
}

/// Download buttons. site.js keeps the visitor's own as the one big button
/// and makes the rest small links; without it they are all buttons.
fn download_buttons(found: &[(Platform, String)]) -> String {
    let mut out = String::from("<div class=\"downloads\">\n");
    for (p, url) in found {
        let _ = writeln!(
            out,
            r#"<a class="button" data-os="{}" data-arch="{}" href="{}">Download for {}</a>"#,
            p.os.key(),
            if p.arch == Arch::Aarch64 { "arm" } else { "x86" },
            esc(url),
            system_name(*p)
        );
    }
    out.push_str("</div>\n");
    out
}

fn buttons(app: &App) -> String {
    let m = &app.manifest;
    let home = app
        .meta
        .homepage
        .as_deref()
        .filter(|h| h.starts_with("https://"))
        .unwrap_or(&m.repository);
    let visit = format!(r#"<a class="button" href="{}">Go to website</a>"#, esc(home));
    if m.kind != Kind::Application {
        return format!(
            "<div class=\"downloads\">{visit}</div>\n<p class=\"hint\">This is for programmers building their own apps.</p>\n"
        );
    }
    let found: Vec<(Platform, String)> = Platform::TARGETS
        .into_iter()
        .filter_map(|p| Some((p, download(app, p).filter(|u| u.starts_with("https://"))?)))
        .collect();
    if found.is_empty() {
        return format!("<div class=\"downloads\">{visit}</div>\n");
    }
    let mut out = download_buttons(&found);
    let _ = writeln!(
        out,
        r#"<p class="hint" id="unavailable" hidden>{} has no download for your computer.</p>"#,
        esc(&m.name)
    );
    if !m.gui {
        out.push_str("<p class=\"hint\">This one has no window. You use it by typing in a terminal.</p>\n");
    }
    out
}

fn app_page(index: &Index, app: &App) -> String {
    let m = &app.manifest;
    let name = esc(&m.name);
    let mut body = format!(
        r#"<p class="back"><a href="/">All applications</a></p>
<div class="title">{}<div><h1>{name}</h1><p>{}</p></div></div>
"#,
        tile(app),
        esc(app.description())
    );
    body.push_str(&buttons(app));
    body.push_str("<dl>");
    let mut fact = |k: &str, v: String| {
        let _ = write!(body, "<div><dt>{k}</dt><dd>{v}</dd></div>");
    };
    let link = |u: &str| {
        format!(
            r#"<a href="{0}" rel="noopener">{1}</a>"#,
            esc(u),
            esc(u.trim_start_matches("https://"))
        )
    };
    fact("Source code", link(&m.repository));
    if let Some(h) = app.meta.homepage.as_deref().filter(|h| h.starts_with("https://")) {
        fact("Website", link(h));
    }
    if let Some(v) = &app.meta.latest_version {
        fact("Latest version", esc(version::display(v)));
    }
    if let Some(l) = &app.meta.license {
        fact("License", esc(l));
    }
    fact("GitHub stars", stars(app.meta.stars));
    fact("Rust", format!("{}% of the code", app.meta.rust_percent));
    if m.kind == Kind::Application {
        let systems: Vec<&str> = Os::ALL
            .iter()
            .filter(|o| app.supports(**o))
            .map(|o| o.label())
            .collect();
        fact("Works on", systems.join(", "));
    }
    body.push_str("</dl>\n");
    if app.meta.archived {
        body.push_str("<p class=\"warn\">This project is archived: its makers no longer work on it.</p>\n");
    }
    if !m.alternatives_to.is_empty() {
        body.push_str("<h2>Replaces</h2>\n<ul class=\"replaces\">\n");
        for alt in &m.alternatives_to {
            let shown = esc(index.incumbent_name(alt.name()));
            let shown = match index.incumbent(alt.name()) {
                Some(i) => format!(r#"<a href="/alternatives/{}/">{shown}</a>"#, esc(&i.id)),
                None => shown,
            };
            let note = alt.notes().map(|n| format!("<p>{}</p>", esc(n))).unwrap_or_default();
            let _ = writeln!(
                body,
                "<li><strong>{shown}</strong> {}{note}</li>",
                relation_badge(alt.relation())
            );
        }
        body.push_str("</ul>\n");
    }
    let old = replaces(index, app);
    let title = match old.first() {
        Some(first) => format!("{}: a Rust alternative to {first}", m.name),
        None => format!("{} · Rustyard", m.name),
    };
    layout(&title, app.description(), &format!("apps/{}/", app.id()), &body)
}

fn alternatives_page(index: &Index, inc: &Incumbent, found: &[(&App, Relation, Option<&str>)]) -> String {
    let name = esc(&inc.name);
    let names: Vec<&str> = found.iter().map(|(a, ..)| a.manifest.name.as_str()).collect();
    let mut body = format!(
        "<p class=\"back\"><a href=\"/\">All applications</a></p>\n<h1>Rust alternatives to {name}</h1>\n<div class=\"list\">\n"
    );
    for (app, relation, note) in found {
        body.push_str(&card(index, app));
        let note = note.map(|n| format!(" {}", esc(n))).unwrap_or_default();
        let _ = writeln!(body, "<p class=\"note\">{}{note}</p>", relation_badge(*relation));
    }
    body.push_str("</div>\n");
    layout(
        &format!("Rust alternatives to {}", inc.name),
        &format!(
            "Programs written in Rust that can replace {}: {}.",
            inc.name,
            names.join(", ")
        ),
        &format!("alternatives/{}/", inc.id),
        &body,
    )
}

fn get_page(index: &Index) -> String {
    let releases = format!("{REPO}/releases/latest");
    let assets = index.rustyard.as_ref().map(|r| r.assets.as_slice()).unwrap_or_default();
    let found: Vec<(Platform, String)> = Platform::TARGETS
        .into_iter()
        // One Mac app fits both kinds.
        .filter(|p| p.os != Os::Macos || p.arch == Arch::Aarch64)
        .map(|p| {
            let part = match (p.os, p.arch) {
                (Os::Macos, _) => "macos-universal",
                (Os::Windows, Arch::Aarch64) => "aarch64-pc-windows",
                (Os::Windows, _) => "x86_64-pc-windows",
                (Os::Linux, Arch::Aarch64) => "aarch64-unknown-linux",
                (Os::Linux, _) => "x86_64-unknown-linux",
            };
            let url = assets
                .iter()
                .find(|a| a.name.contains(part) && !a.name.ends_with(".sha256") && a.url.starts_with(REPO))
                .map_or(releases.clone(), |a| a.url.clone());
            (p, url)
        })
        .collect();
    let body = format!(
        r#"<h1>Get Rustyard</h1>
<p>Finds, installs and updates all of these apps for you. Free.</p>
{}<ul class="steps">
<li data-os="windows"><strong>Windows:</strong> open the downloaded file, then open <b>rustyard</b> inside it. If Windows warns you, that is because we haven’t paid for a certificate yet.</li>
<li data-os="macos"><strong>Mac:</strong> open the downloaded file, then open <b>Rustyard</b>. If it is blocked, go to System Settings, Privacy &amp; Security and choose Open Anyway.</li>
<li data-os="linux"><strong>Linux:</strong> unpack the downloaded file and open <b>rustyard</b> inside it.</li>
</ul>
<p class="hint"><a href="{}">All files and checksums</a></p>
"#,
        download_buttons(&found),
        esc(&releases),
    );
    layout(
        "Get Rustyard for Windows, Mac and Linux",
        "Download Rustyard, the free and open source app store for programs written in Rust.",
        "get/",
        &body,
    )
}

/// Every page as (path, HTML). Paths end in `/` and are empty for the front page.
fn pages(index: &Index) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), home(index)), ("get/".into(), get_page(index))];
    for app in &index.apps {
        out.push((format!("apps/{}/", app.id()), app_page(index, app)));
    }
    for inc in &index.incumbents {
        let found = index.alternatives_for(inc);
        if !found.is_empty() {
            out.push((
                format!("alternatives/{}/", inc.id),
                alternatives_page(index, inc, &found),
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustyard_core::registry::BUNDLED;

    #[test]
    fn every_internal_link_has_a_page() {
        let index = Index::parse(BUNDLED.as_bytes()).unwrap();
        let pages = pages(&index);
        let paths: BTreeSet<&str> = pages.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(paths.len(), pages.len(), "two pages share a path");
        for (path, html) in &pages {
            for link in html.split("href=\"/").skip(1) {
                let link = link.split('"').next().unwrap().split('#').next().unwrap();
                let known = paths.contains(link) || ["style.css", "favicon.png"].contains(&link);
                assert!(known, "{path} links to /{link}");
            }
        }
    }

    #[test]
    fn apps_have_a_download_and_no_commands() {
        let index = Index::parse(BUNDLED.as_bytes()).unwrap();
        let app = index.app("rustdesk").unwrap();
        for p in Platform::TARGETS {
            assert!(download(app, p).is_some(), "RustDesk for {p}");
        }
        for (path, html) in pages(&index) {
            assert!(
                !html.contains("rustyard install") && !html.contains("brew install"),
                "{path}"
            );
            assert!(
                !path.starts_with("apps/") || html.contains("class=\"downloads\""),
                "{path}"
            );
        }
    }

    #[test]
    fn text_from_repositories_cannot_become_markup() {
        let mut index = Index::parse(BUNDLED.as_bytes()).unwrap();
        index.apps[0].manifest.description = Some("<script>alert(1)</script> \"x' & y".into());
        index.apps[0].meta.homepage = Some("javascript:alert(1)".into());
        for (path, html) in pages(&index) {
            assert!(
                !html.contains("<script>alert") && !html.contains("javascript:"),
                "{path}"
            );
        }
        assert_eq!(esc("<a b=\"c'&\">"), "&lt;a b=&quot;c&#39;&amp;&quot;&gt;");
    }
}
