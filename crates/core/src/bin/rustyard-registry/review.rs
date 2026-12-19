//! `review`: for a pull request that adds an application, or points one at
//! another repository, what it would install and, for a new project,
//! VirusTotal's verdict on those files. The workflow posts the result as a
//! comment, so contributors never upload anything themselves.

use super::{enrich, offered_files};
use rustyard_core::manifest::{Manifest, Source};
use rustyard_core::net;
use rustyard_core::policy::Policy;
use rustyard_core::registry;
use rustyard_core::virustotal::{self, Lookup, Scan};
use std::path::Path;
use std::time::{Duration, Instant};

/// Marks the workflow's comment, so a later run edits it instead of adding one.
pub const MARKER: &str = "<!-- rustyard-review -->";

/// The free API allows 4 requests a minute.
const PACE: Duration = Duration::from_secs(15);
/// How long to wait between lookups of a file VirusTotal is still analysing.
const WAIT: Duration = Duration::from_secs(30);
/// Lookups of one file before it counts as still being analysed.
const POLLS: u32 = 12;

/// A file a platform installs.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub name: String,
    pub url: String,
    /// Lowercase hex, when GitHub or the manifest gives it.
    pub sha256: Option<String>,
}

pub trait Scanner {
    fn lookup(&mut self, sha256: &str) -> Result<Lookup, String>;
    fn download(&mut self, url: &str) -> Result<Vec<u8>, String>;
    fn upload(&mut self, name: &str, bytes: &[u8]) -> Result<(), String>;
    /// Before asking again about a file still being analysed.
    fn wait(&mut self);
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Done(Scan),
    Pending,
    Failed(String),
}

/// Look `file` up, upload it when VirusTotal does not know it, and wait up
/// to `polls` more lookups for the analysis.
pub fn scan_file(file: &File, vt: &mut dyn Scanner, polls: u32) -> (Option<String>, Verdict) {
    let mut bytes = None;
    let sha = match &file.sha256 {
        Some(s) => s.to_ascii_lowercase(),
        None => match vt.download(&file.url) {
            Ok(b) => {
                let sha = net::hex(&<sha2::Sha256 as sha2::Digest>::digest(&b));
                bytes = Some(b);
                sha
            }
            Err(e) => return (None, Verdict::Failed(e)),
        },
    };
    let mut uploaded = false;
    for i in 0..=polls {
        match vt.lookup(&sha) {
            Ok(Lookup::Done(scan)) => return (Some(sha), Verdict::Done(scan)),
            Ok(Lookup::Unknown) if !uploaded => {
                let b = match bytes.take() {
                    Some(b) => b,
                    None => match vt.download(&file.url) {
                        Ok(b) => b,
                        Err(e) => return (Some(sha), Verdict::Failed(e)),
                    },
                };
                if let Err(e) = vt.upload(&file.name, &b) {
                    return (Some(sha), Verdict::Failed(e));
                }
                uploaded = true;
            }
            Ok(_) => {}
            Err(e) => return (Some(sha), Verdict::Failed(e)),
        }
        if i < polls {
            vt.wait();
        }
    }
    (Some(sha), Verdict::Pending)
}

/// Why a submitted manifest needs a review: it is new, or it now points at
/// another repository. `None` for any other change.
pub fn reason(submitted: &Manifest, base: Option<&Manifest>) -> Option<String> {
    let canon = |u: &str| u.trim_end_matches('/').trim_end_matches(".git").to_lowercase();
    match base {
        None => Some("New app".into()),
        Some(b) if canon(&b.repository) != canon(&submitted.repository) => Some(format!(
            "Repository changed from {} to {}",
            plain(&b.repository),
            plain(&submitted.repository)
        )),
        Some(_) => None,
    }
}

/// The files the platforms install: release files and fixed URLs.
pub fn files(m: &Manifest, assets: &[rustyard_core::assets::Asset]) -> Vec<File> {
    let mut out: Vec<File> = offered_files(m, assets)
        .into_iter()
        .map(|a| File {
            sha256: a
                .digest
                .as_deref()
                .and_then(virustotal::sha256_of)
                .map(str::to_ascii_lowercase),
            name: a.name,
            url: a.url,
        })
        .collect();
    for o in m.install.values() {
        if let (Ok(Source::Url(_)), Some(url)) = (o.source(), &o.url)
            && !out.iter().any(|f| &f.url == url)
        {
            out.push(File {
                name: url.rsplit('/').next().unwrap_or(url).to_string(),
                sha256: o.sha256.as_deref().map(str::to_ascii_lowercase),
                url: url.clone(),
            });
        }
    }
    out
}

/// One submitted manifest's part of the comment, and whether it may be merged.
pub struct Section {
    pub markdown: String,
    pub ok: bool,
    /// The id of an app this pull request adds, for its badge once merged.
    pub added: Option<String>,
}

pub fn review_one(dir: &Path, submitted: &Path, policy: &Policy, vt: Option<&mut dyn Scanner>) -> Option<Section> {
    let stem = submitted.file_stem()?.to_str()?;
    let failed = |what: String| Section {
        markdown: format!("### `{}`\n\n❌ {}\n", plain(stem), plain(&what)),
        ok: false,
        added: None,
    };
    let manifest = match std::fs::read_to_string(submitted).map_err(|e| e.to_string()) {
        Ok(text) => match Manifest::parse(&text, stem) {
            Ok(m) => m,
            Err(e) => return Some(failed(format!("The manifest does not parse: {e}"))),
        },
        Err(e) => return Some(failed(e)),
    };
    let base = std::fs::read_to_string(dir.join("apps").join(format!("{stem}.toml")))
        .ok()
        .and_then(|t| Manifest::parse(&t, stem).ok());
    let why = reason(&manifest, base.as_ref())?;
    let added = base.is_none().then(|| manifest.id.clone());
    let title = format!("### `{}`\n\n", plain(&manifest.name));
    let resolved = match enrich(manifest, policy) {
        Ok(Some(r)) => r,
        Ok(None) => return Some(failed("Every recent release is blocked.".into())),
        Err(e) => return Some(failed(e)),
    };
    let app = &resolved.app;
    let mut md = title;
    let since = app
        .meta
        .created_at
        .as_deref()
        .and_then(registry::month_year)
        .map(|m| format!(" · on GitHub since {m}"))
        .unwrap_or_default();
    md.push_str(&format!("{why} · {}{since}", registry::stars(app.meta.stars)));
    md.push_str(if app.new_project() {
        " · **New project**\n\n"
    } else {
        " · established\n\n"
    });
    md.push_str("<details><summary>What installs on each platform</summary>\n\n```text\n");
    let status = |l: &&String| !matches!(l.as_str(), "new project" | "established");
    for line in resolved.report.iter().filter(status).chain(&resolved.warn) {
        md.push_str(&plain(line));
        md.push('\n');
    }
    md.push_str("```\n\n</details>\n\n");
    if !app.new_project() {
        md.push_str("✅ Enough people use it to notice a bad release: no scan needed.\n");
        return Some(Section {
            markdown: md,
            ok: true,
            added,
        });
    }
    let files = files(&app.manifest, &app.meta.assets);
    if files.is_empty() {
        md.push_str("✅ Nothing to scan: it installs only through package managers.\n");
        return Some(Section {
            markdown: md,
            ok: true,
            added,
        });
    }
    let Some(vt) = vt else {
        md.push_str("❌ Not scanned: `VIRUSTOTAL_API_KEY` is not set.\n");
        return Some(Section {
            markdown: md,
            ok: false,
            added,
        });
    };
    md.push_str("| File | VirusTotal |\n|---|---|\n");
    let mut ok = true;
    for f in &files {
        let (sha, verdict) = scan_file(f, vt, POLLS);
        let link = sha
            .as_deref()
            .map(|s| format!(" · [report]({})", virustotal::report_url(s)))
            .unwrap_or_default();
        let result = match &verdict {
            Verdict::Done(s) if s.defender => "❌ Microsoft Defender flags it".to_string(),
            Verdict::Done(s) if !s.clean() => format!("⚠️ {} of {} engines flag it", s.flagged, s.engines),
            Verdict::Done(s) => format!("✅ {} of {} engines flag it", s.flagged, s.engines),
            Verdict::Pending => "⏳ VirusTotal is still analysing it: re-run this check in a few minutes".into(),
            Verdict::Failed(e) => format!("❌ Not scanned: {}", plain(e)),
        };
        ok &= matches!(&verdict, Verdict::Done(s) if s.clean());
        md.push_str(&format!("| `{}` | {result}{link} |\n", plain(&f.name)));
    }
    Some(Section {
        markdown: md,
        ok,
        added,
    })
}

/// The whole comment for `sections`, or `None` when there is nothing to say.
pub fn comment(sections: &[Section]) -> Option<String> {
    if sections.is_empty() {
        return None;
    }
    let verdict = if sections.iter().all(|s| s.ok) {
        "✅ Ready for a maintainer's review."
    } else {
        "❌ Not ready to merge: see below. A maintainer will look at it with you."
    };
    let body: Vec<&str> = sections.iter().map(|s| s.markdown.as_str()).collect();
    let badges = if sections.iter().all(|s| s.ok) {
        badges(sections)
    } else {
        String::new()
    };
    Some(format!(
        "{MARKER}\n## New app check\n\n{verdict}\n\n{}\n{badges}---\nA repository with 1,000+ stars, or 100+ stars and 6 months on GitHub, is established. \
         Other apps are new projects: this check scans their files on [VirusTotal](https://www.virustotal.com), \
         and Rustyard labels them before people install them. \
         [Contributing guide](https://github.com/rustyardorg/rustyard/blob/main/CONTRIBUTING.md#new-projects)\n",
        body.join("\n")
    ))
}

/// After the merge each added app has a page on rustyard.store, and its
/// makers can link to it from their README.
fn badges(sections: &[Section]) -> String {
    let ids: Vec<String> = sections.iter().filter_map(|s| s.added.as_deref()).map(plain).collect();
    if ids.is_empty() {
        return String::new();
    }
    let lines: String = ids
        .iter()
        .map(|id| {
            format!("[![Listed on Rustyard](https://rustyard.store/badge.svg)](https://rustyard.store/apps/{id}/)\n")
        })
        .collect();
    format!(
        "### After the merge\n\nOnce the site updates, the app's page is on rustyard.store. \
         If you make it, add this badge to its README so your users find it there:\n\n```markdown\n{lines}```\n\n"
    )
}

/// Text from a manifest or GitHub, safe in a comment: no markup, links or
/// mentions of its own.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '`' => out.push('\''),
            '|' => out.push('/'),
            '<' => out.push('‹'),
            '>' => out.push('›'),
            '[' => out.push('('),
            ']' => out.push(')'),
            '@' => out.push_str("@\u{2060}"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// VirusTotal's API, paced to its free limit.
pub struct VirusTotal {
    key: String,
    last: Option<Instant>,
}

impl VirusTotal {
    pub fn from_env() -> Option<VirusTotal> {
        std::env::var("VIRUSTOTAL_API_KEY")
            .ok()
            .filter(|k| !k.is_empty())
            .map(|key| VirusTotal { key, last: None })
    }

    fn pace(&mut self) {
        if let Some(wait) = self.last.and_then(|t| PACE.checked_sub(t.elapsed())) {
            std::thread::sleep(wait);
        }
        self.last = Some(Instant::now());
    }
}

impl Scanner for VirusTotal {
    fn lookup(&mut self, sha256: &str) -> Result<Lookup, String> {
        self.pace();
        virustotal::lookup(&self.key, sha256).map_err(|e| e.to_string())
    }
    fn download(&mut self, url: &str) -> Result<Vec<u8>, String> {
        virustotal::download(url).map_err(|e| e.to_string())
    }
    fn upload(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.pace();
        virustotal::upload(&self.key, name, bytes).map_err(|e| e.to_string())
    }
    fn wait(&mut self) {
        std::thread::sleep(WAIT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[derive(Default)]
    struct FakeVt {
        answers: Vec<Lookup>,
        lookups: u32,
        uploads: u32,
        downloads: u32,
    }

    impl Scanner for FakeVt {
        fn lookup(&mut self, _sha256: &str) -> Result<Lookup, String> {
            self.lookups += 1;
            Ok(if self.answers.is_empty() {
                Lookup::Pending
            } else {
                self.answers.remove(0)
            })
        }
        fn download(&mut self, _url: &str) -> Result<Vec<u8>, String> {
            self.downloads += 1;
            Ok(b"file".to_vec())
        }
        fn upload(&mut self, _name: &str, _bytes: &[u8]) -> Result<(), String> {
            self.uploads += 1;
            Ok(())
        }
        fn wait(&mut self) {}
    }

    fn scan(defender: bool) -> Scan {
        Scan {
            sha256: SHA.into(),
            flagged: u32::from(defender),
            engines: 60,
            defender,
        }
    }

    fn file(sha256: Option<&str>) -> File {
        File {
            name: "tool.zip".into(),
            url: "https://example.com/tool.zip".into(),
            sha256: sha256.map(str::to_string),
        }
    }

    #[test]
    fn a_known_file_is_only_looked_up() {
        let mut vt = FakeVt {
            answers: vec![Lookup::Done(scan(false))],
            ..FakeVt::default()
        };
        let (sha, v) = scan_file(&file(Some(SHA)), &mut vt, 3);
        assert_eq!((sha.as_deref(), v), (Some(SHA), Verdict::Done(scan(false))));
        assert_eq!((vt.lookups, vt.downloads, vt.uploads), (1, 0, 0));
    }

    #[test]
    fn an_unknown_file_is_uploaded_and_waited_for() {
        let mut vt = FakeVt {
            answers: vec![Lookup::Unknown, Lookup::Pending, Lookup::Done(scan(true))],
            ..FakeVt::default()
        };
        let (_, v) = scan_file(&file(Some(SHA)), &mut vt, 5);
        assert_eq!(v, Verdict::Done(scan(true)));
        assert_eq!((vt.lookups, vt.downloads, vt.uploads), (3, 1, 1));
    }

    #[test]
    fn a_file_without_a_hash_is_downloaded_once() {
        let mut vt = FakeVt {
            answers: vec![Lookup::Unknown],
            ..FakeVt::default()
        };
        let (sha, v) = scan_file(&file(None), &mut vt, 2);
        assert_eq!(v, Verdict::Pending);
        assert_eq!(sha.unwrap().len(), 64);
        assert_eq!((vt.lookups, vt.downloads, vt.uploads), (3, 1, 1));
    }

    fn manifest(repository: &str) -> Manifest {
        Manifest::parse(
            &format!("name = \"tool\"\nrepository = \"{repository}\"\nalternatives_to = [\"grep\"]\ncategory = \"terminal\"\n"),
            "tool",
        )
        .unwrap()
    }

    #[test]
    fn only_new_apps_and_moved_repositories_are_reviewed() {
        let a = manifest("https://github.com/a/tool");
        assert_eq!(reason(&a, None).as_deref(), Some("New app"));
        assert_eq!(reason(&a, Some(&manifest("https://github.com/A/tool/"))), None);
        assert!(
            reason(&a, Some(&manifest("https://github.com/b/tool")))
                .unwrap()
                .starts_with("Repository changed")
        );
    }

    #[test]
    fn the_comment_says_whether_it_is_ready() {
        assert_eq!(comment(&[]), None);
        let ok = Section {
            markdown: "a".into(),
            ok: true,
            added: None,
        };
        let bad = Section {
            markdown: "b".into(),
            ok: false,
            added: None,
        };
        assert!(comment(std::slice::from_ref(&ok)).unwrap().contains("✅ Ready"));
        let both = comment(&[ok, bad]).unwrap();
        assert!(both.starts_with(MARKER) && both.contains("❌ Not ready"));
    }

    #[test]
    fn a_ready_new_app_gets_its_badge_for_after_the_merge() {
        let new = |ok| Section {
            markdown: "a".into(),
            ok,
            added: Some("ripgrep".into()),
        };
        let badge = "[![Listed on Rustyard](https://rustyard.store/badge.svg)](https://rustyard.store/apps/ripgrep/)";
        assert!(comment(&[new(true)]).unwrap().contains(badge));
        assert!(!comment(&[new(false)]).unwrap().contains(badge));
        let moved = Section {
            markdown: "a".into(),
            ok: true,
            added: None,
        };
        assert!(!comment(&[moved]).unwrap().contains("After the merge"));
    }

    #[test]
    fn text_from_outside_cannot_break_the_markdown() {
        assert_eq!(plain("a`b|c<d>\ne"), "a'b/c‹d› e");
        assert_eq!(plain("[x](y) @me"), "(x)(y) @\u{2060}me");
    }
}
