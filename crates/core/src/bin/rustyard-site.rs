//! Writes the website (rustyard.store) from the registry index: a searchable
//! front page, a page per application and a page per program it can replace.
//! The text on them is put together from the registry's facts, so people who
//! search for "Chrome alternative in Rust" get a true answer that stays current.
//! Plain files, so any static host can serve them.
//!
//!   rustyard-site <index.json> <out-dir>

use rustyard_core::api;
use rustyard_core::assets::{self, Filter, Resolution};
use rustyard_core::credits::{self, PEOPLE, Person};
use rustyard_core::manifest::{Kind, Relation, Source};
use rustyard_core::platform::{Arch, Os, Platform};
use rustyard_core::registry::{App, FEATURED, Incumbent, Index};
use rustyard_core::version;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::io::Cursor;
use std::path::Path;
use std::process::ExitCode;

const SITE: &str = "https://rustyard.store";
/// The Cloudflare Worker with the search API and the remote MCP server (`worker/`).
const API: &str = "https://api.rustyard.store";
const REPO: &str = "https://github.com/rustyardorg/rustyard";
/// Every page sends no referrer. Links to Rustyard's repository send the
/// origin alone, never the page, so GitHub's traffic page can count the site.
const TO_REPO: &str = r#"referrerpolicy="origin""#;
const GET: &str = "<p class=\"hint\">Rustyard installs these apps for you and keeps them up to date. <a href=\"/get/\">Get Rustyard</a>, it’s free.</p>\n";
const SAFETY: &str = "Rustyard checks where software comes from, not what it does. Being open source or written in Rust does not make software safe.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (index, out, search) = match args.as_slice() {
        [index, out] => (index, out, None),
        [index, out, search] => (index, out, Some(Path::new(search))),
        _ => {
            eprintln!("usage: rustyard-site <index.json> <out-dir> [<site-search package dir>]");
            return ExitCode::FAILURE;
        }
    };
    match build(Path::new(index), Path::new(out), search) {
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

/// `search` is the folder `wasm-bindgen --out-name site-search` wrote the
/// rustyard-site-search package to. Without it the front page has no search.
fn build(index: &Path, out: &Path, search: Option<&Path>) -> rustyard_core::Result<usize> {
    let raw = std::fs::read(index)?;
    let mut index = Index::parse(&raw)?;
    for (path, bytes) in api_files(&index, &raw)? {
        let file = out.join(path);
        std::fs::create_dir_all(file.parent().expect("API files are in a folder"))?;
        std::fs::write(file, bytes)?;
    }
    // After the API files, which keep the registry's own logo addresses.
    local_icons(&mut index, out);
    let mut pages = pages(&index);
    if let Some(dir) = search {
        let glue = std::fs::read(dir.join("site-search.js"))?;
        let wasm = std::fs::read(dir.join("site-search_bg.wasm"))?;
        let home = &mut pages[0].1;
        *home = with_search(home, &glue, &wasm);
        std::fs::write(out.join("site-search.js"), glue)?;
        std::fs::write(out.join("site-search.wasm"), wasm)?;
    }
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
    let summary = llms(&index);
    let not_found = not_found();
    let files: [(&str, &[u8]); 9] = [
        ("llms.txt", summary.as_bytes()),
        ("sitemap.xml", map.as_bytes()),
        (
            "robots.txt",
            b"User-agent: *\nAllow: /\nSitemap: https://rustyard.store/sitemap.xml\n",
        ),
        ("404.html", not_found.as_bytes()),
        ("style.css", STYLE),
        ("site.js", SITE_JS),
        ("logo.png", include_bytes!("../../../rustyard/assets/logo-256.png")),
        ("favicon.png", include_bytes!("../../../rustyard/assets/logo-64.png")),
        // The "R" of the headline, as the official vector so it stays sharp
        // at any size; the stylesheet fills it with orange.
        (
            "rust-logo.svg",
            include_bytes!("../../../rustyard/assets/rust-logo.svg"),
        ),
    ];
    for (name, bytes) in files {
        std::fs::write(out.join(name), bytes)?;
    }
    Ok(pages.len())
}

const STYLE: &[u8] = include_bytes!("../../../../site/style.css");
const SITE_JS: &[u8] = include_bytes!("../../../../site/site.js");

/// The address of a stylesheet or script, with a version taken from its
/// contents: `/style.css?v=1a2b3c4d5e`. The host lets browsers keep these
/// files for hours, so a changed file needs a new address to reach visitors
/// with the pages that need it.
fn asset(name: &str) -> String {
    let bytes = match name {
        "style.css" => STYLE,
        "site.js" => SITE_JS,
        _ => panic!("no asset named {name}"),
    };
    versioned(name, bytes)
}

fn versioned(name: &str, bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    let version: String = hash[..5].iter().map(|b| format!("{b:02x}")).collect();
    format!("/{name}?v={version}")
}

/// Points the front page's search data at the search's WebAssembly, which
/// site.js loads.
fn with_search(home: &str, glue: &[u8], wasm: &[u8]) -> String {
    home.replacen(
        SEARCH_DATA,
        &format!(
            r#"<script type="application/json" id="search-data" data-glue="{}" data-wasm="{}">"#,
            versioned("site-search.js", glue),
            versioned("site-search.wasm", wasm)
        ),
        1,
    )
}

const SEARCH_DATA: &str = r#"<script type="application/json" id="search-data">"#;

fn not_found() -> String {
    format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Not found · Rustyard</title>\
<link rel=\"stylesheet\" href=\"{}\"><main><h1>Nothing here.</h1><p><a href=\"/\">Search all applications</a></p></main></html>\n",
        asset("style.css")
    )
}

/// Logos are shown at 44 CSS pixels; twice that stays sharp on high-density
/// screens.
const ICON_SIZE: u32 = 88;
/// Logos are other people's files, so their size is capped before and while
/// decoding them.
const ICON_MAX_DOWNLOAD: u64 = 4 * 1024 * 1024;
const ICON_MAX_SIDE: u32 = 4096;

/// Shrink a downloaded logo to at most `ICON_SIZE` square (the page shows it
/// whole, `object-fit: contain`) and encode it as a PNG.
fn shrink_icon(bytes: &[u8]) -> Option<Vec<u8>> {
    use image::{ImageFormat, ImageReader, Limits, codecs::png, imageops::FilterType};
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(ICON_MAX_SIDE);
    limits.max_image_height = Some(ICON_MAX_SIDE);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut img = reader.decode().ok()?;
    if img.width() > ICON_SIZE || img.height() > ICON_SIZE {
        img = img.resize(ICON_SIZE, ICON_SIZE, FilterType::Lanczos3);
    }
    // Most logos are opaque, often with an alpha channel all the same:
    // dropping it saves a quarter of the pixels.
    let rgba = img.to_rgba8();
    let img = if rgba.pixels().any(|p| p[3] < 255) {
        image::DynamicImage::ImageRgba8(rgba)
    } else {
        image::DynamicImage::ImageRgb8(img.to_rgb8())
    };
    let mut out = Vec::new();
    let encoder = png::PngEncoder::new_with_quality(&mut out, png::CompressionType::Best, png::FilterType::Adaptive);
    img.write_with_encoder(encoder).ok()?;
    Some(out)
}

/// Fetch every logo once, shrink it and write it under `out/icons/` with a
/// name from its contents, then point the apps at that copy, so visitors never
/// load a logo from elsewhere. A logo that cannot be fetched or read is
/// dropped, and its tile shows a letter instead.
fn local_icons(index: &mut Index, out: &Path) {
    let urls: BTreeSet<String> = index
        .apps
        .iter()
        .filter_map(|a| a.meta.icon.clone())
        .filter(|u| u.starts_with("https://"))
        .collect();
    let urls: Vec<String> = urls.into_iter().collect();
    let dir = out.join("icons");
    let mut icons = BTreeMap::new();
    if !urls.is_empty() && std::fs::create_dir_all(&dir).is_ok() {
        for chunk in urls.chunks(8) {
            std::thread::scope(|s| {
                let jobs: Vec<_> = chunk
                    .iter()
                    .map(|url| {
                        let dir = &dir;
                        s.spawn(move || {
                            let bytes = rustyard_core::net::get_bytes(url, ICON_MAX_DOWNLOAD)
                                .map_err(|e| eprintln!("icon {url}: {e}"))
                                .ok()?;
                            let Some(png) = shrink_icon(&bytes) else {
                                eprintln!("icon {url}: not a PNG or JPEG image this can read");
                                return None;
                            };
                            let name = format!("{}.png", rustyard_core::net::hex(&Sha256::digest(&png)[..8]));
                            std::fs::write(dir.join(&name), &png).ok()?;
                            Some((url.clone(), format!("/icons/{name}")))
                        })
                    })
                    .collect();
                icons.extend(jobs.into_iter().filter_map(|j| j.join().ok().flatten()));
            });
        }
    }
    println!("fetched {} of {} logos", icons.len(), urls.len());
    for app in &mut index.apps {
        app.meta.icon = app.meta.icon.as_ref().and_then(|u| icons.get(u)).cloned();
    }
}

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
        format!("{:.1}k", n as f64 / 1000.0).replace(".0k", "k")
    } else {
        n.to_string()
    }
}

/// Facts for search engines (schema.org). `<` is escaped so that no text can
/// end the script element.
fn json_ld(graph: Vec<Value>) -> String {
    let data = json!({ "@context": "https://schema.org", "@graph": graph });
    format!(
        "<script type=\"application/ld+json\">{}</script>\n",
        data.to_string().replace('<', "\\u003c")
    )
}

fn breadcrumbs(steps: &[(&str, &str)]) -> Value {
    let items: Vec<Value> = steps
        .iter()
        .enumerate()
        .map(|(i, (name, path))| {
            json!({ "@type": "ListItem", "position": i + 1, "name": name, "item": format!("{SITE}/{path}") })
        })
        .collect();
    json!({ "@type": "BreadcrumbList", "itemListElement": items })
}

/// "a", "a and b", "a, b and c".
fn listed<S: AsRef<str>>(words: &[S]) -> String {
    match words {
        [] => String::new(),
        [one] => one.as_ref().to_string(),
        [first @ .., last] => {
            let first: Vec<&str> = first.iter().map(AsRef::as_ref).collect();
            format!("{} and {}", first.join(", "), last.as_ref())
        }
    }
}

/// `2026-04-06T19:24:18Z` as "April 2026".
fn month(date: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let (year, rest) = date.split_once('-')?;
    let n: usize = rest.get(..2)?.parse().ok()?;
    Some(format!("{} {year}", MONTHS.get(n.checked_sub(1)?)?))
}

fn systems(app: &App) -> Vec<&'static str> {
    Os::ALL
        .iter()
        .filter(|o| app.supports(**o))
        .map(|o| if *o == Os::Macos { "Mac" } else { o.label() })
        .collect()
}

/// The license, when GitHub recognises it.
fn license(app: &App) -> Option<&str> {
    app.meta
        .license
        .as_deref()
        .filter(|l| !l.is_empty() && !["NOASSERTION", "Other"].contains(l))
}

/// The project's own words, as one sentence without emoji.
fn plain(text: &str) -> String {
    let kept: String = text
        .chars()
        .filter(|c| c.is_ascii() || c.is_alphanumeric() || "–—’‘“”…".contains(*c))
        .collect();
    let kept = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = if kept.is_empty() || kept.ends_with(['.', '!', '?', '…']) {
        ""
    } else {
        "."
    };
    format!("{kept}{end}")
}

fn kind_name(app: &App) -> &'static str {
    match (app.manifest.kind, app.manifest.gui) {
        (Kind::Application, true) => "app",
        (Kind::Application, false) => "terminal program",
        (Kind::Library, _) => "programming library",
        (Kind::Framework, _) => "programming framework",
    }
}

/// Questions people type into a search engine, answered from the registry.
/// Answers are plain text.
fn questions(index: &Index, app: &App) -> Vec<(String, String)> {
    let m = &app.manifest;
    let name = &m.name;
    let mut qa = Vec::new();
    let systems = systems(app);
    let mut what = format!("{name} is ");
    let kind = kind_name(app);
    let open = if license(app).is_some() { "open source " } else { "" };
    let article = if open.is_empty() && !kind.starts_with('a') {
        "a"
    } else {
        "an"
    };
    let written = if app.partial_rust() {
        "partly written in Rust"
    } else {
        "written in Rust"
    };
    let _ = write!(what, "{article} {open}{kind} {written}");
    if m.kind == Kind::Application && !systems.is_empty() {
        let _ = write!(what, " for {}", listed(&systems));
    }
    let _ = write!(
        what,
        ". In short: {} {}% of its code is Rust, and it has {} stars on GitHub.",
        plain(app.description()),
        app.meta.rust_percent,
        stars(app.meta.stars)
    );
    qa.push((format!("What is {name}?"), what));
    for alt in &m.alternatives_to {
        let old = index.incumbent_name(alt.name());
        let mut answer = match alt.relation() {
            Relation::Direct => format!("Yes. {name} does the same job as {old} and works in a similar way."),
            Relation::Partial => format!("Partly. {name} covers some of what {old} does, but not everything."),
        };
        if let Some(n) = alt.notes() {
            let _ = write!(answer, " {}", plain(n));
        }
        qa.push((format!("Can {name} replace {old}?"), answer));
    }
    if let Some(l) = license(app) {
        qa.push((
            format!("Is {name} open source?"),
            format!(
                "Yes. The code is public at {} under the {l} license.",
                m.repository.trim_start_matches("https://")
            ),
        ));
    }
    if m.kind == Kind::Application && !systems.is_empty() {
        let missing: Vec<&str> = ["Windows", "Mac", "Linux"]
            .into_iter()
            .filter(|s| !systems.contains(s))
            .collect();
        let mut answer = format!("{name} works on {}.", listed(&systems));
        if !missing.is_empty() {
            let _ = write!(answer, " We found no version for {}.", listed(&missing));
        }
        qa.push((format!("Does {name} work on Windows, Mac and Linux?"), answer));
        let mut answer = format!(
            "Download it with the button on this page. Or get Rustyard, search for {name} and click Install; Rustyard then tells you when there is a new version."
        );
        if let Some(v) = &app.meta.latest_version {
            let _ = write!(answer, " The latest version is {}", version::display(v));
            if let Some(when) = app.meta.released_at.as_deref().and_then(month) {
                let _ = write!(answer, ", from {when}");
            }
            answer.push('.');
        }
        qa.push((format!("How do I install {name}?"), answer));
    }
    qa
}

/// A short list of everything here, for tools that read text instead of pages.
fn llms(index: &Index) -> String {
    let mut out = format!(
        "# Rustyard\n\n> A free, open-source app store and package manager for programs written in Rust. It lists {} of them, says which well-known programs each can replace, and installs and updates them on Windows, Mac and Linux. {SAFETY}\n\n## Who makes it\n\n{people} About: {SITE}/about/\n\n## For agents\n\n- [Agents guide]({SITE}/agents/): MCP servers, search API and data files\n- Search: `GET {API}/v1/search?q=<program or app>` (JSON; searching for a program finds what replaces it)\n- Remote MCP (read-only): `{API}/mcp` (streamable HTTP)\n- Local MCP (search and install): `rustyard mcp` (stdio)\n- [All applications as JSON]({SITE}/api/v1/apps.json), [OpenAPI]({SITE}/api/v1/openapi.json)\n\n## Applications\n\n",
        index.apps.len(),
        people = credits::summary()
    );
    for app in &index.apps {
        let old: Vec<String> = app
            .manifest
            .alternatives_to
            .iter()
            .map(|a| {
                let part = if a.relation() == Relation::Partial {
                    " (partly)"
                } else {
                    ""
                };
                format!("{}{part}", index.incumbent_name(a.name()))
            })
            .collect();
        let old = if old.is_empty() {
            String::new()
        } else {
            format!(" Replaces {}.", listed(&old))
        };
        let part = if app.partial_rust() {
            " Partly written in Rust."
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "- [{}]({SITE}/apps/{}/): {}{old}{part}",
            app.manifest.name,
            app.id(),
            plain(app.description())
        );
    }
    out
}

/// The public data under /api/v1/, for agents and other programs. The
/// records are `rustyard_core::api`'s; `index.json` is the registry index
/// byte for byte, so `gh attestation verify` still works on it.
fn api_files(index: &Index, raw: &[u8]) -> rustyard_core::Result<Vec<(String, Vec<u8>)>> {
    let mut out = vec![
        ("api/v1/index.json".to_string(), raw.to_vec()),
        (
            "api/v1/apps.json".into(),
            json(&api::List::new(
                index,
                index.apps.iter().map(|a| api::record(index, a)).collect(),
            ))?,
        ),
        (
            "api/v1/incumbents.json".into(),
            json(&api::List::new(
                index,
                index.incumbents.iter().map(|i| api::incumbent(index, i)).collect(),
            ))?,
        ),
        (
            "api/v1/categories.json".into(),
            json(&api::List::new(index, api::categories(index)))?,
        ),
        (
            "api/v1/openapi.json".into(),
            include_bytes!("../../../../site/openapi.json").to_vec(),
        ),
    ];
    for app in &index.apps {
        out.push((
            format!("api/v1/apps/{}.json", app.id()),
            json(&api::detail(index, app))?,
        ));
    }
    Ok(out)
}

fn json<T: serde::Serialize>(value: &T) -> rustyard_core::Result<Vec<u8>> {
    let mut v = serde_json::to_vec(value)?;
    v.push(b'\n');
    Ok(v)
}

fn agents_page(index: &Index) -> String {
    let body = format!(
        r#"<h1>Use Rustyard from AI agents</h1>
<p>Claude, Codex, Cursor and other agents can search the {n} applications here, find what replaces a program, and install apps on your computer through Rustyard.</p>
<h2>On your computer: <code>rustyard mcp</code></h2>
<p>An MCP server that comes with Rustyard. Agents can search, read details, list what Rustyard installed, scan for programs with a Rust alternative, and install, update or uninstall apps. Each change needs your approval. It refuses downloads it cannot verify, installers that need administrator rights and package managers other than Homebrew, and tells you the command to run yourself instead.</p>
<pre><code>claude mcp add rustyard -- rustyard mcp</code></pre>
<p>Codex, in <code>~/.codex/config.toml</code>:</p>
<pre><code>[mcp_servers.rustyard]
command = "rustyard"
args = ["mcp"]</code></pre>
<p>Other agents: run the command <code>rustyard mcp</code> as a stdio MCP server. <a href="/get/">Get Rustyard</a> first.</p>
<h2>On the web: {api}/mcp</h2>
<p>A read-only MCP server for agents that cannot run programs, such as claude.ai and ChatGPT. It searches the registry and returns details and alternatives. It installs nothing.</p>
<pre><code>claude mcp add --transport http rustyard-web {api}/mcp</code></pre>
<h2>Search API</h2>
<pre><code>GET {api}/v1/search?q=postman
GET {api}/v1/alternatives/vscode
GET {api}/v1/apps/ripgrep</code></pre>
<p>Search ranks results the way Rustyard does: searching for a program you use finds what replaces it. <code>os</code> (<code>windows</code>, <code>macos</code>, <code>linux</code>), <code>category</code> and <code>limit</code> narrow the results. Queries are not logged.</p>
<h2>Data files</h2>
<p>The whole registry as JSON, rebuilt after every change. No key, no limit, any origin.</p>
<ul>
<li><a href="{SITE}/api/v1/apps.json">/api/v1/apps.json</a>: every application</li>
<li><code>/api/v1/apps/&lt;id&gt;.json</code>: one application with its release files and SHA-256 digests</li>
<li><a href="{SITE}/api/v1/incumbents.json">/api/v1/incumbents.json</a>: programs Rustyard knows a replacement for</li>
<li><a href="{SITE}/api/v1/categories.json">/api/v1/categories.json</a></li>
<li><a href="{SITE}/api/v1/index.json">/api/v1/index.json</a>: the registry index Rustyard itself reads</li>
<li><a href="{SITE}/api/v1/openapi.json">/api/v1/openapi.json</a>: OpenAPI description of all of the above</li>
</ul>
<p>Records carry <code>"schema": 1</code>. Within a schema version fields are only added, never renamed or removed. In a terminal, <code>rustyard search</code>, <code>info</code> and <code>list</code> print the same records with <code>--json</code>.</p>
"#,
        n = index.apps.len(),
        api = API,
    );
    layout(
        "Rustyard MCP server and API: Rust apps for AI agents",
        "Connect Claude, ChatGPT, Codex or Cursor to Rustyard’s registry of Rust apps: a local and a remote MCP server, a REST API and open JSON data. No key needed.",
        "agents/",
        &body,
    )
}

/// A person as schema.org sees them, with an id the other pages point to.
fn person_ld(p: &Person) -> Value {
    let mut same: Vec<&str> = p.linkedin.into_iter().collect();
    same.push(p.github);
    json!({
        "@type": "Person",
        "@id": person_id(p),
        "name": p.name,
        "url": p.linkedin.unwrap_or(p.github),
        "sameAs": same,
        "jobTitle": credits::ROLE,
        "worksFor": { "@type": "Organization", "name": credits::EMPLOYER.0, "url": credits::EMPLOYER.1 },
        "memberOf": { "@id": format!("{SITE}/#organization") },
    })
}

fn person_id(p: &Person) -> String {
    format!("{SITE}/about/#{}", p.login.to_lowercase())
}

fn rustyard_ld() -> Vec<Value> {
    let people: Vec<Value> = PEOPLE.iter().map(|p| json!({ "@id": person_id(p) })).collect();
    vec![
        json!({
            "@type": "Organization",
            "@id": format!("{SITE}/#organization"),
            "name": "Rustyard",
            "url": format!("{SITE}/"),
            "logo": format!("{SITE}/logo.png"),
            "sameAs": [REPO],
            "member": people,
        }),
        json!({
            "@type": "SoftwareApplication",
            "@id": format!("{SITE}/#app"),
            "name": "Rustyard",
            "description": "A free, open-source app store and package manager for applications written in Rust. It finds Rust alternatives to programs you use and installs them on Windows, macOS and Linux, with an MCP server and a public API for AI agents.",
            "url": format!("{SITE}/"),
            "applicationCategory": "UtilitiesApplication",
            "operatingSystem": "Windows, macOS, Linux",
            "license": "https://opensource.org/licenses/MIT",
            "codeRepository": REPO,
            "offers": { "@type": "Offer", "price": "0", "priceCurrency": "USD" },
            "author": people,
            "publisher": { "@id": format!("{SITE}/#organization") },
        }),
    ]
}

fn about_page() -> String {
    let summary = esc(&credits::summary()).replace(
        credits::EMPLOYER.0,
        &format!(r#"<a href="{}">{}</a>"#, credits::EMPLOYER.1, credits::EMPLOYER.0),
    );
    let mut body = format!(
        r#"<h1>Who makes Rustyard</h1>
<p class="intro">{summary} It is free and open source under the MIT license, and <a {TO_REPO} href="{REPO}/graphs/contributors">people outside the team</a> add apps and fixes too.</p>
<ul class="people">
"#
    );
    for p in &PEOPLE {
        let mut links = Vec::new();
        if let Some(l) = p.linkedin {
            links.push(format!(r#"<a href="{}">LinkedIn</a>"#, esc(l)));
        }
        links.push(format!(r#"<a href="{}">GitHub ({})</a>"#, esc(p.github), esc(p.login)));
        let _ = writeln!(
            body,
            r#"<li id="{}"><h2>{}</h2><p>{}</p></li>"#,
            esc(&p.login.to_lowercase()),
            esc(p.name),
            links.join(" · ")
        );
    }
    body.push_str("</ul>\n");
    let mut graph = vec![json!({
        "@type": "AboutPage",
        "url": format!("{SITE}/about/"),
        "name": format!("Who makes Rustyard: {}", credits::names()),
        "about": { "@id": format!("{SITE}/#app") },
        "mainEntity": PEOPLE.iter().map(|p| json!({ "@id": person_id(p) })).collect::<Vec<_>>(),
    })];
    graph.extend(PEOPLE.iter().map(person_ld));
    graph.extend(rustyard_ld());
    graph.push(breadcrumbs(&[("Rustyard", ""), ("About", "about/")]));
    body.push_str(&json_ld(graph));
    layout(
        "About Rustyard: the team behind the open-source Rust app store",
        &format!(
            "Rustyard, the free, open-source Rust app store, is a team effort by {}, AI engineers at {}. They started it together.",
            credits::names(),
            credits::EMPLOYER.0
        ),
        "about/",
        &body,
    )
}

/// Rustyard's own stars, counted by the Site workflow when it builds the pages.
/// The visitor's browser never asks GitHub.
fn own_stars() -> Option<u64> {
    std::env::var("RUSTYARD_STARS").ok()?.trim().parse().ok()
}

fn layout(title: &str, description: &str, path: &str, body: &str) -> String {
    let (title, description) = (esc(title), esc(description));
    let count = own_stars().map(|n| format!(" ({})", stars(n))).unwrap_or_default();
    let nav_count = own_stars().map(|n| format!(" {}", stars(n))).unwrap_or_default();
    let authors = credits::names();
    let (style, script) = (asset("style.css"), asset("site.js"));
    format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; img-src 'self'; base-uri 'none'; form-action 'self'">
<meta name="referrer" content="no-referrer">
<title>{title}</title>
<meta name="description" content="{description}">
<meta name="author" content="{authors}">
<link rel="canonical" href="{SITE}/{path}">
<meta property="og:title" content="{title}">
<meta property="og:description" content="{description}">
<meta property="og:type" content="website">
<meta property="og:url" content="{SITE}/{path}">
<meta property="og:image" content="{SITE}/logo.png">
<link rel="icon" href="/favicon.png">
<link rel="stylesheet" href="{style}">
<script src="{script}" defer></script>
</head>
<body>
<header>
<a class="brand" href="/"><img src="/favicon.png" width="34" height="34" alt=""><span>rustyard</span></a>
<nav><a href="/#apps">Apps</a><a href="/alternatives/">Replace</a><a href="/about/">About</a><a {TO_REPO} href="{REPO}" aria-label="Star Rustyard on GitHub">★ Star{nav_count}</a><a class="button" href="/get/">Get Rustyard</a></nav>
</header>
<main>
{body}</main>
<footer>
<p>{SAFETY}</p>
<p>Rustyard is free and open source, made by <a href="/about/">{authors}</a>. <a {TO_REPO} href="{REPO}">★ Star it on GitHub{count}</a></p>
<p>No accounts, cookies or tracking. <a {TO_REPO} href="{REPO}/blob/main/CONTRIBUTING.md">Add an application</a> · <a href="/agents/">For AI agents</a></p>
<p class="credit">Rust logo © Rust Foundation, <a href="https://creativecommons.org/licenses/by/4.0/">CC-BY 4.0</a>, from <a href="https://github.com/rust-lang/rust-artwork">rust-lang/rust-artwork</a>, recoloured. Rustyard is not affiliated with or endorsed by the Rust Foundation.</p>
</footer>
</body>
</html>
"##
    )
}

/// The app's logo, from the site's own copy (see [`local_icons`]), or its
/// first letter.
fn tile(app: &App) -> String {
    match app.meta.icon.as_deref().filter(|u| u.starts_with("/icons/")) {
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

fn flags(app: &App) -> String {
    let mut flag = String::new();
    if app.unofficial().is_some() {
        flag.push_str(r#" <span class="flag">Unofficial</span>"#);
    }
    if let Some(note) = app.partial_rust_note() {
        let _ = write!(
            flag,
            r#" <span class="flag part" title="{}">Partly Rust · {}%</span>"#,
            esc(&note),
            app.meta.rust_percent
        );
    }
    if let Some(note) = app.new_project_note() {
        let _ = write!(
            flag,
            r#" <span class="flag new" title="{}">New project</span>"#,
            esc(&note)
        );
    }
    flag
}

fn card(index: &Index, app: &App) -> String {
    let old = replaces(index, app);
    let flag = flags(app);
    // site.js swaps the struck names for the one a search matched.
    format!(
        r#"<a class="card" href="/apps/{id}/" data-id="{id}">{tile}<span class="what"><s>{old}</s><strong>{name}{flag}</strong><span class="about">{about}</span></span><span class="stars" title="GitHub stars"><span aria-hidden="true">★</span> {stars}<span class="sr"> GitHub stars</span></span></a>
"#,
        id = esc(app.id()),
        tile = tile(app),
        old = esc(&old.join(", ")),
        name = esc(&app.manifest.name),
        about = esc(app.description()),
        stars = stars(app.meta.stars),
    )
}

/// What the front page's search reads (crates/site-search): registry/index.json
/// cut down to the fields `search::search` uses and those an [`Index`] needs, in
/// the index's order. `<` is escaped so that no text can end the script element.
fn search_data(index: &Index) -> String {
    let apps: Vec<Value> = index
        .apps
        .iter()
        .map(|a| {
            let m = &a.manifest;
            json!({
                "manifest": {
                    "id": m.id,
                    "name": m.name,
                    "repository": m.repository,
                    "binaries": m.binaries,
                    "alternatives_to": m.alternatives_to,
                    "category": m.category,
                    "description": m.description,
                    "unofficial": m.unofficial,
                },
                "meta": {
                    "description": a.meta.description,
                    "stars": a.meta.stars,
                    "platforms": a.meta.platforms,
                    "unofficial": a.meta.unofficial,
                    "partial_rust": a.meta.partial_rust,
                    "new_project": a.meta.new_project,
                },
            })
        })
        .collect();
    let incumbents: Vec<Value> = index
        .incumbents
        .iter()
        .map(|i| json!({ "id": i.id, "name": i.name, "aliases": i.aliases }))
        .collect();
    json!({
        "schema": index.schema,
        "generated_at": index.generated_at,
        "apps": apps,
        "incumbents": incumbents,
    })
    .to_string()
    .replace('<', "\\u003c")
}

/// Popular swaps, as on the app's Discover page: the first alternative that
/// is all Rust for each of [`FEATURED`].
fn swaps(index: &Index) -> String {
    let mut out = String::new();
    for id in FEATURED {
        let Some(inc) = index.incumbent(id) else { continue };
        let Some((app, rel, _)) = index
            .alternatives_for(inc)
            .into_iter()
            .find(|(a, ..)| !a.partial_rust())
        else {
            continue;
        };
        let _ = writeln!(
            out,
            r#"<a class="swap" href="/apps/{}/"><s>{}</s><strong>{}</strong>{}</a>"#,
            esc(app.id()),
            esc(&inc.name),
            esc(&app.manifest.name),
            relation_tag(rel)
        );
    }
    if out.is_empty() {
        return out;
    }
    format!("<section id=\"swaps\">\n<h2>Popular swaps</h2>\n<div class=\"swaps\">\n{out}</div>\n</section>\n")
}

fn home(index: &Index) -> String {
    // The app's order with nothing typed: all-Rust apps first, then by stars.
    let mut apps: Vec<&App> = index.apps.iter().collect();
    apps.sort_by(|a, b| {
        a.partial_rust()
            .cmp(&b.partial_rust())
            .then(b.meta.stars.cmp(&a.meta.stars))
            .then(a.manifest.name.cmp(&b.manifest.name))
    });
    let categories: BTreeSet<&str> = apps.iter().filter_map(|a| a.manifest.category.as_deref()).collect();
    let mut body = format!(
        r#"<section class="hero">
<h1>There’s a <span class="rust"><span class="r" aria-hidden="true"></span><span class="sr">R</span>ust</span> alternative for that.</h1>
<form role="search" action="/" method="get">
<label for="q">What do you want to replace?</label>
<input id="q" name="q" type="search" placeholder="VS Code, grep, tmux, Elasticsearch…" autocomplete="off" autofocus>
</form>
</section>
{swaps}<section id="apps">
<div class="bar"><h2 id="count" aria-live="polite">{n} applications</h2><div class="chips"><button type="button" data-category="" aria-pressed="true">All</button>"#,
        swaps = swaps(index),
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
<p id="none" hidden>Nothing found. Try what the software does, like “search” or “terminal”, or <a {TO_REPO} href="{REPO}/issues/new">suggest an application</a>.</p>
</section>
{SEARCH_DATA}{}</script>
"#,
        search_data(index)
    );
    // Who makes Rustyard, so search engines connect the names to it.
    let mut graph = vec![json!({
        "@type": "WebSite",
        "@id": format!("{SITE}/#website"),
        "name": "Rustyard",
        "url": format!("{SITE}/"),
        "publisher": { "@id": format!("{SITE}/#organization") },
    })];
    graph.extend(rustyard_ld());
    graph.extend(PEOPLE.iter().map(person_ld));
    body.push_str(&json_ld(graph));
    layout(
        "Rustyard: find and install Rust alternatives to the apps you use",
        "Free, open-source app store for apps written in Rust. Find Rust alternatives to VS Code, grep or Postman and install them on Windows, macOS and Linux.",
        "",
        &body,
    )
}

/// The relation as a short tag: the dot or ring and its name, with what it
/// means on hover, like the app's tag.
fn relation_tag(r: Relation) -> String {
    let (class, meaning) = match r {
        Relation::Direct => ("direct", "Same job, same way of working."),
        Relation::Partial => ("partial", "Overlaps, but works differently."),
    };
    format!(
        r#"<span class="rel {class}" title="{meaning}"><span class="mark" aria-hidden="true"></span><strong>{}</strong></span>"#,
        esc(r.label())
    )
}

/// How closely an alternative matches, as in the app: a filled dot for
/// direct, a ring for partial, the name, and what it means.
fn relation_badge(r: Relation) -> String {
    let (class, meaning) = match r {
        Relation::Direct => ("direct", "same job, same way of working."),
        Relation::Partial => ("partial", "overlaps, but works differently."),
    };
    format!(
        r#"<span class="rel {class}"><span class="mark" aria-hidden="true"></span><strong>{}</strong>: {meaning}</span>"#,
        esc(r.label())
    )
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
    // `assets::prune` keeps what these queries pick in the index.
    assets::site_formats(platform.os)
        .iter()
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

/// A link to the repository, where the visitor stars it. Outside
/// `.downloads`, which site.js empties down to one button.
fn star(app: &App) -> String {
    let count = match app.meta.stars {
        0 => String::new(),
        n => format!(" · {}", stars(n)),
    };
    format!(
        "<p class=\"star\"><a class=\"button quiet\" href=\"{}\" rel=\"noopener\">★ Star on GitHub{count}</a> <span>Like it? A star tells its developers it helped.</span></p>\n",
        esc(&app.manifest.repository)
    )
}

fn star_rustyard(app: &App) -> String {
    if app.manifest.repository.trim_end_matches('/').eq_ignore_ascii_case(REPO) {
        return String::new();
    }
    let count = own_stars().map(|n| format!(" · {}", stars(n))).unwrap_or_default();
    format!(
        "<p class=\"star\"><a class=\"button quiet\" {TO_REPO} href=\"{REPO}\">★ Star Rustyard{count}</a> <span>Found {} here? A star helps more people find Rustyard.</span></p>\n",
        esc(&app.manifest.name)
    )
}

fn app_page(index: &Index, app: &App) -> String {
    let m = &app.manifest;
    let name = esc(&m.name);
    let mut body = format!(
        r#"<p class="back"><a href="/">All applications</a></p>
<div class="title">{}<div><h1>{name}{}</h1><p>{}</p></div></div>
"#,
        tile(app),
        flags(app),
        esc(app.description())
    );
    // Said before the download buttons, so it is read before installing.
    if let Some(note) = app.partial_rust_note() {
        let _ = writeln!(body, "<p class=\"callout part\">{}</p>", esc(&note));
    }
    if let Some(note) = app.new_project_note() {
        let _ = writeln!(
            body,
            "<p class=\"callout new\">{} Rustyard shows what is known about the file before it installs, \
             with a link to check it on <a href=\"https://www.virustotal.com\" rel=\"noopener\">VirusTotal</a>.</p>",
            esc(&note)
        );
    }
    body.push_str(&buttons(app));
    body.push_str(&star(app));
    body.push_str(&star_rustyard(app));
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
    if let Some(d) = app.meta.pushed_at.as_deref() {
        fact("Last activity", esc(d.get(..10).unwrap_or(d)));
    }
    if m.kind == Kind::Application {
        let systems: Vec<&str> = Os::ALL
            .iter()
            .filter(|o| app.supports(**o))
            .map(|o| o.label())
            .collect();
        fact("Works on", systems.join(", "));
        let managers: Vec<&str> = m.managers().iter().map(|m| m.label()).collect();
        if !managers.is_empty() {
            fact("Package managers", managers.join(", "));
        }
    }
    body.push_str("</dl>\n");
    if let Some(note) = app.unofficial_note() {
        let _ = writeln!(body, "<p class=\"warn\">{}</p>", esc(&note));
    }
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
    let qa = questions(index, app);
    body.push_str("<section class=\"qa\">\n");
    for (q, a) in &qa {
        let _ = writeln!(body, "<h2>{}</h2>\n<p>{}</p>", esc(q), esc(a));
    }
    body.push_str("</section>\n");

    // Other answers to the same need, so nobody ends up on a dead end.
    let mut seen = BTreeSet::from([app.id()]);
    let mut similar = String::new();
    for alt in &m.alternatives_to {
        let Some(inc) = index.incumbent(alt.name()) else {
            continue;
        };
        for (other, ..) in index.alternatives_for(inc) {
            if seen.insert(other.id()) {
                similar.push_str(&card(index, other));
            }
        }
    }
    if m.kind == Kind::Application {
        body.push_str(GET);
    }
    if !similar.is_empty() {
        let _ = write!(body, "<h2>Similar apps</h2>\n<div class=\"list\">\n{similar}</div>\n");
    }

    let path = format!("apps/{}/", app.id());
    let mut facts = json!({
        "@type": if m.kind == Kind::Application { "SoftwareApplication" } else { "SoftwareSourceCode" },
        "name": m.name,
        "description": plain(app.description()),
        "url": format!("{SITE}/{path}"),
        "sameAs": [m.repository],
    });
    if m.kind == Kind::Application {
        facts["operatingSystem"] = json!(systems(app).join(", "));
        facts["applicationCategory"] = json!(m.category);
        if let Some(v) = &app.meta.latest_version {
            facts["softwareVersion"] = json!(version::display(v));
        }
    } else {
        facts["programmingLanguage"] = json!("Rust");
        facts["codeRepository"] = json!(m.repository);
    }
    if let Some(l) = license(app) {
        facts["license"] = json!(l);
    }
    let faq: Vec<Value> = qa
        .iter()
        .map(|(q, a)| json!({ "@type": "Question", "name": q, "acceptedAnswer": { "@type": "Answer", "text": a } }))
        .collect();
    body.push_str(&json_ld(vec![
        facts,
        json!({ "@type": "FAQPage", "mainEntity": faq }),
        breadcrumbs(&[("Rustyard", ""), (&m.name, &path)]),
    ]));

    // The closest match names the page: "Zed: VS Code alternative written in Rust".
    let best = m
        .alternatives_to
        .iter()
        .find(|a| a.relation() == Relation::Direct)
        .or(m.alternatives_to.first())
        .map(|a| index.incumbent_name(a.name()));
    let written = if app.partial_rust() {
        "partly written in Rust"
    } else {
        "written in Rust"
    };
    let title = match best {
        Some(old) => format!("{}: {old} alternative {written}", m.name),
        None => format!("{}: {written} · Rustyard", m.name),
    };
    let on = systems(app);
    let mut about = plain(app.description());
    if m.kind == Kind::Application && !on.is_empty() {
        let _ = write!(about, " Download {} for {}.", m.name, listed(&on));
    }
    layout(&title, &about, &path, &body)
}

/// `found` are written mainly in Rust; `partial` only partly, and are
/// listed apart, after them.
fn alternatives_page(
    index: &Index,
    inc: &Incumbent,
    found: &[(&App, Relation, Option<&str>)],
    partial: &[(&App, Relation, Option<&str>)],
) -> String {
    let old = &inc.name;
    let name = esc(old);
    let names: Vec<&str> = found.iter().map(|(a, ..)| a.manifest.name.as_str()).collect();
    let partial_names: Vec<&str> = partial.iter().map(|(a, ..)| a.manifest.name.as_str()).collect();
    let direct: Vec<&str> = found
        .iter()
        .filter(|(_, r, _)| *r == Relation::Direct)
        .map(|(a, ..)| a.manifest.name.as_str())
        .collect();
    // Answer first: people and search engines read the top.
    let mut intro = match direct.as_slice() {
        [] if names.is_empty() => format!(
            "No alternative to {old} written mainly in Rust is listed yet. {} {} partly written in Rust.",
            listed(&partial_names),
            if partial_names.len() == 1 { "is" } else { "are" }
        ),
        [] if names.len() == 1 => format!(
            "{} is an alternative to {old} written in Rust, but it does not do everything {old} does.",
            names[0]
        ),
        [] => format!(
            "{} are alternatives to {old} written in Rust. None of them does everything {old} does.",
            listed(&names)
        ),
        [one] => format!("{one} is an alternative to {old} written in Rust. It does the same job in a similar way."),
        many => format!(
            "{} are alternatives to {old} written in Rust. They do the same job in a similar way.",
            listed(many)
        ),
    };
    if !direct.is_empty() && direct.len() < names.len() {
        let partly: Vec<&str> = names.iter().copied().filter(|n| !direct.contains(n)).collect();
        let _ = write!(
            intro,
            " {} {} part of it.",
            listed(&partly),
            if partly.len() == 1 { "covers" } else { "cover" }
        );
    }
    if let Some((top, ..)) = found
        .iter()
        .max_by_key(|(a, ..)| a.meta.stars)
        .filter(|_| found.len() > 1)
    {
        let _ = write!(
            intro,
            " The most popular is {}, with {} stars on GitHub.",
            top.manifest.name,
            stars(top.meta.stars)
        );
    }
    let heading = if found.is_empty() {
        format!("{old} alternatives partly written in Rust")
    } else {
        format!("{old} alternatives written in Rust")
    };
    let mut body = format!(
        "<p class=\"back\"><a href=\"/alternatives/\">All programs you can replace</a></p>\n<h1>{}</h1>\n<p class=\"intro\">{}</p>\n",
        esc(&heading),
        esc(&intro)
    );
    let list = |body: &mut String, apps: &[(&App, Relation, Option<&str>)]| {
        body.push_str("<div class=\"list\">\n");
        for (app, relation, note) in apps {
            body.push_str(&card(index, app));
            let on = systems(app);
            let mut line = note.map(|n| format!(" {}", plain(n))).unwrap_or_default();
            if app.manifest.kind == Kind::Application && !on.is_empty() {
                let _ = write!(line, " For {}.", listed(&on));
            }
            if app.manifest.kind == Kind::Application && !app.manifest.gui {
                line.push_str(" Used in a terminal.");
            }
            let _ = writeln!(
                body,
                "<p class=\"note\">{}{}</p>",
                relation_badge(*relation),
                esc(&line)
            );
        }
        body.push_str("</div>\n");
    };
    if !found.is_empty() {
        list(&mut body, found);
    }
    if !partial.is_empty() {
        let _ = writeln!(
            body,
            "<h2>Partly written in Rust</h2>\n<p class=\"hint\">Rust is the second largest language in these. Rustyard lists them so you know they exist, but does not suggest them in place of {name}.</p>"
        );
        list(&mut body, partial);
    }
    body.push_str(GET);
    if !inc.aliases.is_empty() {
        let _ = writeln!(
            body,
            "<p class=\"hint\">Also worth a look if you searched for: {}.</p>",
            esc(&inc.aliases.join(", "))
        );
    }
    let path = format!("alternatives/{}/", inc.id);
    let items: Vec<Value> = found
        .iter()
        .chain(partial)
        .enumerate()
        .map(|(i, (a, ..))| {
            json!({ "@type": "ListItem", "position": i + 1, "name": a.manifest.name, "url": format!("{SITE}/apps/{}/", a.id()) })
        })
        .collect();
    body.push_str(&json_ld(vec![
        json!({ "@type": "ItemList", "name": heading, "itemListElement": items }),
        breadcrumbs(&[("Rustyard", ""), ("Alternatives", "alternatives/"), (old, &path)]),
    ]));
    let title = match (found, partial_names.as_slice()) {
        ([], [one]) => format!("{old} alternative partly written in Rust: {one}"),
        ([], many) => format!("{} {old} alternatives partly written in Rust", many.len()),
        ([_], _) => format!("{old} alternative written in Rust: {}", names[0]),
        _ => format!("{} {old} alternatives written in Rust", found.len()),
    };
    layout(&title, &intro, &path, &body)
}

/// Every program with a Rust alternative, so each of those pages is one
/// click from anywhere.
fn alternatives_index(index: &Index) -> String {
    let mut rows: Vec<(&Incumbent, Vec<String>)> = index
        .incumbents
        .iter()
        .map(|i| {
            let found = index.alternatives_for(i);
            let names = found
                .iter()
                .map(|(a, ..)| {
                    if a.partial_rust() {
                        format!("{} (partly Rust)", a.manifest.name)
                    } else {
                        a.manifest.name.clone()
                    }
                })
                .collect();
            (i, names)
        })
        .filter(|(_, names): &(_, Vec<String>)| !names.is_empty())
        .collect();
    rows.sort_by_key(|(i, _)| i.name.to_lowercase());
    let mut body = format!(
        "<p class=\"back\"><a href=\"/\">All applications</a></p>\n<h1>Programs with a Rust alternative</h1>\n<p class=\"intro\">Find the program you use today. We list alternatives written in Rust for {} of them.</p>\n<ul class=\"replaces\">\n",
        rows.len()
    );
    for (inc, names) in &rows {
        let _ = writeln!(
            body,
            "<li><a href=\"/alternatives/{}/\">{}</a>: {}</li>",
            esc(&inc.id),
            esc(&inc.name),
            esc(&names.join(", "))
        );
    }
    body.push_str("</ul>\n");
    layout(
        "Programs with an alternative written in Rust",
        "A list of well-known programs and the alternatives to them written in Rust, for Windows, Mac and Linux.",
        "alternatives/",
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
<div id="thanks" class="thanks" hidden>
<p><strong>Your download has started.</strong> Follow the step above to open it.</p>
<p>Like the idea? If you have a GitHub account, <a {TO_REPO} href="{REPO}">★ give Rustyard a star</a>.{}</p>
</div>
<p class="hint"><a {TO_REPO} href="{}">All files and checksums</a></p>
"#,
        download_buttons(&found),
        own_stars()
            .map(|n| format!(" {} people have so far.", stars(n)))
            .unwrap_or_default(),
        esc(&releases),
    );
    layout(
        "Download Rustyard for Windows, Mac and Linux",
        "Download Rustyard, the free, open-source app store for apps written in Rust, for Windows 10 and 11, macOS 11 or later and Linux, on x64 and ARM64.",
        "get/",
        &body,
    )
}

/// Every page as (path, HTML). Paths end in `/` and are empty for the front page.
fn pages(index: &Index) -> Vec<(String, String)> {
    let mut out = vec![
        (String::new(), home(index)),
        ("get/".into(), get_page(index)),
        ("alternatives/".into(), alternatives_index(index)),
        ("agents/".into(), agents_page(index)),
        ("about/".into(), about_page()),
    ];
    for app in &index.apps {
        out.push((format!("apps/{}/", app.id()), app_page(index, app)));
    }
    for inc in &index.incumbents {
        let (partial, found): (Vec<_>, Vec<_>) = index
            .alternatives_for(inc)
            .into_iter()
            .partition(|(a, ..)| a.partial_rust());
        if !found.is_empty() || !partial.is_empty() {
            out.push((
                format!("alternatives/{}/", inc.id),
                alternatives_page(index, inc, &found, &partial),
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustyard_core::registry::bundled;
    use rustyard_core::search;

    #[test]
    fn api_files_cover_every_app_and_keep_the_index_intact() {
        let index = Index::parse(bundled().as_bytes()).unwrap();
        let files: std::collections::BTreeMap<String, Vec<u8>> =
            api_files(&index, bundled().as_bytes()).unwrap().into_iter().collect();
        assert_eq!(files["api/v1/index.json"], bundled().as_bytes());
        for app in &index.apps {
            let id = app.id();
            assert!(id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && !id.starts_with('.'));
            let v: Value = serde_json::from_slice(&files[&format!("api/v1/apps/{id}.json")]).unwrap();
            assert_eq!(v["id"], id);
        }
        let apps: Value = serde_json::from_slice(&files["api/v1/apps.json"]).unwrap();
        assert_eq!(apps["schema"], 1);
        assert_eq!(apps["items"].as_array().unwrap().len(), index.apps.len());
        let spec: Value = serde_json::from_slice(&files["api/v1/openapi.json"]).unwrap();
        assert_eq!(spec["openapi"], "3.1.0");
    }

    #[test]
    fn stylesheets_and_scripts_are_addressed_by_their_contents() {
        let index = Index::parse(bundled().as_bytes()).unwrap();
        let style = asset("style.css");
        assert!(style.starts_with("/style.css?v=") && style.len() == "/style.css?v=".len() + 10);
        assert_ne!(asset("site.js"), asset("style.css"));
        let home = home(&index);
        for a in ["style.css", "site.js"] {
            assert!(home.contains(&format!("\"{}\"", asset(a))), "{a}");
            assert!(!home.contains(&format!("\"/{a}\"")), "{a} without a version");
        }
        assert!(not_found().contains(&style));
    }

    #[test]
    fn the_front_page_loads_the_search_by_its_contents() {
        let index = Index::parse(bundled().as_bytes()).unwrap();
        let plain = home(&index);
        assert!(!plain.contains("data-glue"), "no search without its files");
        let home = with_search(&plain, b"glue", b"wasm");
        let glue = format!("data-glue=\"{}\"", versioned("site-search.js", b"glue"));
        let wasm = format!("data-wasm=\"{}\"", versioned("site-search.wasm", b"wasm"));
        assert!(home.contains(&format!(r#"id="search-data" {glue} {wasm}>"#)), "{home}");
        assert_ne!(with_search(&plain, b"glue", b"other"), home);
    }

    #[test]
    fn every_internal_link_has_a_page() {
        let index = Index::parse(bundled().as_bytes()).unwrap();
        let pages = pages(&index);
        let paths: BTreeSet<&str> = pages.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(paths.len(), pages.len(), "two pages share a path");
        for (path, html) in &pages {
            for link in html.split("href=\"/").skip(1) {
                let link = link.split('"').next().unwrap().split(['#', '?']).next().unwrap();
                let known = paths.contains(link) || ["style.css", "favicon.png"].contains(&link);
                assert!(known, "{path} links to /{link}");
            }
        }
    }

    #[test]
    fn logos_are_served_from_the_site() {
        let mut index = Index::parse(bundled().as_bytes()).unwrap();
        let app = index.apps.iter().find(|a| a.meta.icon.is_some()).unwrap();
        let url = app.meta.icon.clone().unwrap();
        // Not fetched: the letter, never the remote file.
        assert!(tile(app).starts_with("<span class=\"tile\""));
        for (path, html) in pages(&index) {
            assert!(!html.contains(&url) && !html.contains("src=\"https:"), "{path}");
            assert!(html.contains("img-src 'self';"), "{path}");
        }
        let id = app.id().to_string();
        let app = index.apps.iter_mut().find(|a| a.id() == id).unwrap();
        app.meta.icon = Some("/icons/abc.png".into());
        assert!(tile(app).contains(r#"src="/icons/abc.png""#));
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::DynamicImage::new_rgba8(w, h)
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn logos_are_shrunk_and_capped() {
        let small = |bytes: &[u8]| image::load_from_memory(&shrink_icon(bytes).unwrap()).unwrap();
        let big = small(&png(1254, 627));
        assert_eq!((big.width(), big.height()), (88, 44));
        let tiny = small(&png(32, 32));
        assert_eq!((tiny.width(), tiny.height()), (32, 32));
        assert!(shrink_icon(&png(ICON_MAX_SIDE + 1, 1)).is_none());
        assert!(shrink_icon(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>").is_none());
    }

    #[test]
    fn apps_have_a_download_and_no_commands() {
        let index = Index::parse(bundled().as_bytes()).unwrap();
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
    fn front_page_carries_the_search_data_and_the_popular_swaps() {
        let index = Index::parse(bundled().as_bytes()).unwrap();
        let html = home(&index);
        let start = html
            .find(r#"<script type="application/json" id="search-data">"#)
            .unwrap();
        let json = &html[start..];
        let json = &json[json.find('>').unwrap() + 1..json.find("</script>").unwrap()];
        let data: Value = serde_json::from_str(json).unwrap();
        let ids: Vec<&str> = data["apps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["manifest"]["id"].as_str().unwrap())
            .collect();
        let want: Vec<&str> = index.apps.iter().map(|a| a.id()).collect();
        assert_eq!(ids, want, "the index's order, which search breaks ties with");
        let carried: Index = serde_json::from_str(json).expect("the search reads it as an index");
        for q in ["vscode", "grep", "replace grep", "terminal", "partly", ""] {
            let ids = |i: &Index| -> Vec<(String, i64)> {
                search::search(i, q, Some(Os::Linux))
                    .iter()
                    .map(|h| (h.app.id().to_string(), h.score))
                    .collect()
            };
            assert_eq!(ids(&carried), ids(&index), "{q}");
        }
        assert_eq!(data["incumbents"].as_array().unwrap().len(), index.incumbents.len());
        for app in &index.apps {
            assert!(
                html.contains(&format!(r#"data-id="{}""#, esc(app.id()))),
                "{}",
                app.id()
            );
        }
        assert!(html.contains(r#"<section id="swaps">"#));
        assert!(html.contains(r#"href="/apps/zed/"><s>VS Code</s><strong>Zed</strong>"#));
    }

    #[test]
    fn every_page_credits_the_people_who_make_rustyard() {
        let index = Index::parse(bundled().as_bytes()).unwrap();
        let names = credits::names();
        for (path, html) in pages(&index) {
            assert!(
                html.contains(&format!(r#"<meta name="author" content="{names}">"#)),
                "{path}"
            );
            assert!(
                html.contains(&format!(r#"made by <a href="/about/">{names}</a>"#)),
                "{path}"
            );
        }
        let about = about_page();
        for p in &PEOPLE {
            assert!(about.contains(&format!("<h2>{}</h2>", p.name)), "{}", p.name);
            assert!(about.contains(&format!(r#"href="{}""#, p.github)), "{}", p.name);
            if let Some(l) = p.linkedin {
                assert!(about.contains(&format!(r#"href="{l}">LinkedIn</a>"#)), "{}", p.name);
                // In the structured data too, so search engines link the profiles.
                assert!(about.contains(&format!(r#""{l}""#)), "{}", p.name);
            }
        }
        let home = home(&index);
        for p in &PEOPLE {
            assert!(home.contains(&format!(r#""name":"{}""#, p.name)), "{}", p.name);
        }
        assert!(llms(&index).contains(&credits::summary()));
        assert!(!about.contains("most of"), "a team effort, not one author");
        assert!(about.contains(r#"<a href="https://wybe.me">Wybe Robotics</a>"#));
    }

    #[test]
    fn star_counts_read_like_the_app() {
        assert_eq!(stars(999), "999");
        assert_eq!(stars(136_000), "136k");
        assert_eq!(stars(136_400), "136.4k");
    }

    #[test]
    fn app_pages_link_to_starring_their_own_repository() {
        let index = Index::parse(bundled().as_bytes()).unwrap();
        let pages = pages(&index);
        for app in &index.apps {
            let path = format!("apps/{}/", app.id());
            let (_, html) = pages.iter().find(|(p, _)| *p == path).expect(&path);
            let link = format!(
                r#"<p class="star"><a class="button quiet" href="{}""#,
                esc(&app.manifest.repository)
            );
            assert!(html.contains(&link), "{path}");
        }
        let (_, ripgrep) = pages.iter().find(|(p, _)| p == "apps/ripgrep/").unwrap();
        let count = stars(index.app("ripgrep").unwrap().meta.stars);
        assert!(ripgrep.contains(&format!(">★ Star on GitHub · {count}</a>")));
    }

    #[test]
    fn pruned_assets_give_the_same_downloads() {
        let index = Index::parse(bundled().as_bytes()).unwrap();
        for app in &index.apps {
            let mut pruned = app.clone();
            assets::prune(&pruned.manifest, &mut pruned.meta.assets);
            for p in Platform::TARGETS {
                assert_eq!(download(&pruned, p), download(app, p), "{} on {p}", app.id());
            }
        }
    }

    #[test]
    fn app_pages_also_ask_for_a_star_for_rustyard() {
        let index = Index::parse(bundled().as_bytes()).unwrap();
        let html = app_page(&index, index.app("ripgrep").unwrap());
        let ours = format!(r#"<p class="star"><a class="button quiet" {TO_REPO} href="{REPO}">★ Star Rustyard"#);
        assert!(html.contains(&ours));
        assert!(html.contains("Found ripgrep here?"));
    }

    #[test]
    fn links_to_the_repository_tell_github_only_the_site() {
        let index = Index::parse(bundled().as_bytes()).unwrap();
        for (path, html) in pages(&index) {
            assert!(
                html.contains(r#"<meta name="referrer" content="no-referrer">"#),
                "{path}"
            );
            let files = html.matches(&format!(r#"href="{REPO}/releases/download/"#)).count();
            let links = html.matches(&format!(r#"href="{REPO}"#)).count() - files;
            let told = html.matches(&format!(r#"{TO_REPO} href="{REPO}"#)).count();
            assert!(links > 0, "{path}");
            assert_eq!(links, told, "{path}");
        }
    }

    #[test]
    fn app_pages_name_package_managers() {
        let mut index = Index::parse(bundled().as_bytes()).unwrap();
        let app = index.apps.iter_mut().find(|a| a.id() == "ripgrep").unwrap();
        app.manifest.packages = [("winget", "A.Rg"), ("homebrew", "rg-x"), ("homebrew-cask", "rg-y")]
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .into();
        let html = app_page(&index, index.app("ripgrep").unwrap());
        assert!(html.contains("<dt>Package managers</dt><dd>WinGet, Homebrew</dd>"));
        assert!(!html.contains("A.Rg") && !html.contains("rg-x"));
    }

    #[test]
    fn pages_answer_what_people_search_for() {
        let mut index = Index::parse(bundled().as_bytes()).unwrap();
        let app = index.apps.iter_mut().find(|a| a.id() == "rustdesk").unwrap();
        app.manifest.description = Some("🖥 Remote </script> desktop".into());
        let pages = pages(&index);
        let page = |p: &str| &pages.iter().find(|(path, _)| path == p).unwrap().1;
        let rustdesk = page("apps/rustdesk/");
        assert!(rustdesk.contains("alternative written in Rust</title>"));
        assert!(rustdesk.contains("<h2>Can RustDesk replace TeamViewer?</h2>"));
        assert!(page("alternatives/teamviewer/").contains("<h1>TeamViewer alternatives written in Rust</h1>"));

        let mut titles = BTreeSet::new();
        for (path, html) in &pages {
            let title = html.split("<title>").nth(1).unwrap().split("</title>").next().unwrap();
            assert!(titles.insert(title), "{path} shares its title: {title}");
            if let Some(data) = html.split("application/ld+json\">").nth(1) {
                let data = data.split("</script>").next().unwrap();
                serde_json::from_str::<Value>(data).unwrap_or_else(|e| panic!("{path}: {e}"));
            }
        }
    }

    #[test]
    fn a_new_project_is_labelled_before_its_downloads() {
        let mut index = Index::parse(bundled().as_bytes()).unwrap();
        let app = index.apps.iter_mut().find(|a| a.id() == "rustdesk").unwrap();
        app.meta.new_project = true;
        app.meta.stars = 12;
        app.meta.created_at = Some("2026-11-02T10:00:00Z".into());
        let pages = pages(&index);
        let rustdesk = &pages.iter().find(|(path, _)| path == "apps/rustdesk/").unwrap().1;
        assert!(rustdesk.contains("<span class=\"flag new\""), "{rustdesk}");
        let note = rustdesk
            .find("<p class=\"callout new\">New project: 12 stars, on GitHub since November 2026.")
            .unwrap();
        assert!(note < rustdesk.find("<dl>").unwrap());
    }

    #[test]
    fn partial_rust_is_labelled_and_listed_apart() {
        let mut index = Index::parse(bundled().as_bytes()).unwrap();
        let app = index.apps.iter_mut().find(|a| a.id() == "rustdesk").unwrap();
        app.meta.partial_rust = true;
        app.meta.rust_percent = 44;
        let pages = pages(&index);
        let page = |p: &str| &pages.iter().find(|(path, _)| path == p).unwrap().1;
        let rustdesk = page("apps/rustdesk/");
        assert!(
            rustdesk.contains("alternative partly written in Rust</title>"),
            "{rustdesk}"
        );
        // The label sits beside the name, and the note before the downloads.
        assert!(
            rustdesk.contains("<h1>RustDesk <span class=\"flag part\""),
            "{rustdesk}"
        );
        assert!(rustdesk.contains(">Partly Rust · 44%</span></h1>"));
        let note = rustdesk
            .find("<p class=\"callout part\">Partly written in Rust: Rust is 44% of the code")
            .unwrap();
        assert!(note < rustdesk.find("<dl>").unwrap());
        let teamviewer = page("alternatives/teamviewer/");
        let (main, apart) = teamviewer.split_once("<h2>Partly written in Rust</h2>").unwrap();
        assert!(!main.contains("href=\"/apps/rustdesk/\""));
        assert!(apart.contains("href=\"/apps/rustdesk/\"") && apart.contains("Partly Rust · 44%</span>"));
        assert!(page("alternatives/").contains("RustDesk (partly Rust)"));
    }

    #[test]
    fn words() {
        assert_eq!(listed(&["a", "b", "c"]), "a, b and c");
        assert_eq!(listed(&["a"]), "a");
        assert_eq!(month("2026-04-06T19:24:18Z").as_deref(), Some("April 2026"));
        assert_eq!(month("soon"), None);
        assert_eq!(plain("✨ Fast  thing 🦀"), "Fast thing.");
    }

    #[test]
    fn text_from_repositories_cannot_become_markup() {
        let mut index = Index::parse(bundled().as_bytes()).unwrap();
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
