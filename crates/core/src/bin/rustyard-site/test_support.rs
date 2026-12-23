//! What tests of several modules share.

use crate::generate::pages;
use crate::people::{Contributor, Faces, Work};
use crate::pictures::Picture;
use crate::requests::{Request, Requests};
use rustyard_core::features::{Claim, State};
use rustyard_core::platform::Os;
use rustyard_core::registry::{Index, bundled};
use rustyard_core::{assets, self_update};
use std::io::Cursor;

pub(super) fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    image::DynamicImage::new_rgba8(w, h)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

pub(super) fn thanks() -> Vec<Contributor> {
    vec![
        Contributor {
            login: "Squirreljetpack".into(),
            avatar: Some(Picture {
                path: "/avatars/0a1b2c3d4e5f6071.png".into(),
                png: vec![1, 2, 3],
            }),
            ..Contributor::default()
        },
        Contributor {
            login: "erkamyaman".into(),
            ..Contributor::default()
        },
    ]
}

/// A contributor on each of the two lowest levels, and an MVP.
pub(super) fn crew_members() -> Vec<Contributor> {
    let person = |login: &str, merged, on_rustyard| Contributor {
        login: login.into(),
        avatar: None,
        work: Work {
            merged,
            apps: 1,
            updates: 0,
            fixes: 0,
            improvements: 0,
            on_rustyard,
            stamps: vec![&rustyard_core::crew::STAMPS[0]],
        },
    };
    vec![person("one", 1, 0), person("three", 3, 0), person("fixer", 1, 1)]
}

/// A request of each kind, on the bundled index: open, being built and ready.
pub(super) fn requests() -> Requests {
    let request = |id, name: &str, votes, building| Request {
        id,
        name: name.into(),
        votes,
        building,
    };
    Requests(Some(vec![
        request(1, "Blender", 14, false),
        request(2, "Audacity", 9, true),
        request(3, "Notion", 2, false),
        request(4, "vscode", 5, false),
    ]))
}

pub(super) const RELEASE: &str = "https://github.com/rustyardorg/rustyard/releases/download/v9.0.0/";
pub(super) const ZIP: &str = "rustyard-v9.0.0-x86_64-pc-windows-msvc.zip";
pub(super) const SETUP: &str = "rustyard-v9.0.0-x86_64-pc-windows-msvc-setup.exe";
pub(super) const SETUP_SHA256: &str = "rustyard-v9.0.0-x86_64-pc-windows-msvc-setup.exe.sha256";
pub(super) const ARM_ZIP: &str = "rustyard-v9.0.0-aarch64-pc-windows-msvc.zip";
pub(super) const ARM_SETUP: &str = "rustyard-v9.0.0-aarch64-pc-windows-msvc-setup.exe";

/// The bundled index when Rustyard's newest release has these files.
pub(super) fn index_with(names: &[&str]) -> Index {
    let mut index = Index::parse(bundled().as_bytes()).unwrap();
    let assets = names
        .iter()
        .map(|n| assets::Asset {
            name: n.to_string(),
            url: format!("{RELEASE}{n}"),
            size: 1,
            digest: None,
        })
        .collect();
    index.rustyard = Some(self_update::Release {
        version: "v9.0.0".into(),
        assets,
    });
    index
}

pub(super) const SIGNING_LINK: &str = r#"<a href="/code-signing/">Code signing policy</a>"#;

/// One page as [`pages`] has it.
pub(super) fn page_at(path: &str) -> String {
    let index = Index::parse(bundled().as_bytes()).unwrap();
    pages(&index, &Faces::default(), &Requests::default())
        .into_iter()
        .find(|(p, _)| p == path)
        .unwrap_or_else(|| panic!("no page at /{path}"))
        .1
}

/// What is inside `<main>`, so without the header and the footer.
pub(super) fn main_of(html: &str) -> &str {
    let (_, main) = html.split_once(r#"<main id="main">"#).unwrap();
    main.split_once("</main>").unwrap().0
}

pub(super) fn without_tags(html: &str) -> String {
    html.split('<')
        .map(|s| s.split_once('>').map_or(s, |(_, text)| text))
        .collect()
}

pub(super) const EVIDENCE: &str = "https://github.com/BurntSushi/ripgrep/blob/master/README.md";

/// The bundled index with one feature, which ripgrep says it has on
/// two systems, and no other claims.
pub(super) fn index_with_a_claim() -> Index {
    let mut index = Index::parse(bundled().as_bytes()).unwrap();
    index.features = vec![rustyard_core::features::Feature {
        id: "gpu-rendering".into(),
        name: "GPU <rendering>".into(),
        aliases: vec!["gpu".into()],
        applies_to: Vec::new(),
        description: Some("Draws with the graphics card.".into()),
        renamed_from: Vec::new(),
    }];
    for app in &mut index.apps {
        app.meta.features.clear();
    }
    let ripgrep = index.apps.iter_mut().find(|a| a.id() == "ripgrep").unwrap();
    ripgrep.meta.features = vec![Claim {
        feature: "gpu-rendering".into(),
        state: State::Yes,
        source: rustyard_core::features::Source::Extracted,
        evidence: EVIDENCE.into(),
        quote: Some(r#"Uses the "GPU" & <wgpu>"#.into()),
        checked: None,
        note: None,
        os: vec![Os::Macos, Os::Linux],
    }];
    index
}

pub(super) fn feature_list(html: &str) -> Option<&str> {
    let start = html.find(r#"<div class="feats-list""#)?;
    Some(&html[start..start + html[start..].find("</div>")?])
}
