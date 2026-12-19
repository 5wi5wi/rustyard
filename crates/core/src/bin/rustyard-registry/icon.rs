//! An application's own icon, found among the files of its repository, for
//! applications whose manifest names none and whose owner is a person, so
//! there is no organisation avatar to fall back on.

/// The most the app and the site download for a logo.
pub const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MIN_SIDE: u32 = 64;
/// Candidates downloaded before giving up, so a repository full of
/// non-square logos costs a few requests, not dozens.
const TRIES: usize = 3;

const SKIPPED_FOLDERS: &[&str] = &[
    "node_modules",
    "test",
    "tests",
    "fixture",
    "fixtures",
    "example",
    "examples",
    "vendor",
    "third_party",
    "third-party",
    "old",
    "archive",
    "legacy",
    "deprecated",
    "partners",
    "screenshots",
];
/// Copies made for a website, store listing or phone build, used only when
/// nothing closer to the application turns up.
const SECOND_CHOICE_FOLDERS: &[&str] = &[
    "docs",
    "doc",
    "documentation",
    "website",
    "site",
    "web",
    "www",
    "public",
    "ios",
    "android",
    "fastlane",
    "mobile",
    "design",
    "flutter",
    "gen",
];
const ICON_FOLDERS: &[&str] = &["icons", "icon"];
/// Folders where a file named only by its size (`128x128@2x.png`) is the
/// app icon, besides an icon folder or an `app` folder inside one.
const ICON_SET_FOLDERS: &[&str] = &["res", "resources"];

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    second_choice: bool,
    logo: bool,
    outside_icon_folder: bool,
    size: u8,
    depth: usize,
}

/// Paths of `paths` that look like the application's icon, best first.
/// `names` are the application's id, name, repository and binaries.
pub fn candidates<'a>(paths: &'a [String], names: &[&str]) -> Vec<&'a str> {
    let names: Vec<String> = names.iter().map(|n| letters(n)).filter(|n| !n.is_empty()).collect();
    let mut ranked: Vec<(Rank, &str)> = paths
        .iter()
        .filter_map(|p| Some((rank(p, &names)?, p.as_str())))
        .collect();
    ranked.sort();
    ranked.into_iter().map(|(_, p)| p).collect()
}

/// A PNG that is square and at least `MIN_SIDE` pixels across, read from its header.
pub fn usable(png: &[u8]) -> bool {
    let side = |at: usize| png.get(at..at + 4).map(|b| u32::from_be_bytes(b.try_into().unwrap()));
    png.starts_with(b"\x89PNG\r\n\x1a\n")
        && png.get(12..16) == Some(b"IHDR")
        && matches!((side(16), side(20)), (Some(w), Some(h)) if w == h && w >= MIN_SIDE)
}

/// The URL of the first usable candidate, trying at most `TRIES`.
pub fn find(
    paths: &[String],
    names: &[&str],
    url: impl Fn(&str) -> String,
    mut fetch: impl FnMut(&str) -> Option<Vec<u8>>,
) -> Option<String> {
    candidates(paths, names)
        .into_iter()
        .take(TRIES)
        .map(url)
        .find(|u| fetch(u).is_some_and(|bytes| usable(&bytes)))
}

fn rank(path: &str, names: &[String]) -> Option<Rank> {
    if !path.chars().all(|c| c.is_ascii_alphanumeric() || "._/@+-".contains(c)) {
        return None;
    }
    let lower = path.to_ascii_lowercase();
    let mut folders: Vec<&str> = lower.strip_suffix(".png")?.split('/').collect();
    let stem = folders.pop()?;
    if folders.iter().any(|f| SKIPPED_FOLDERS.contains(f)) {
        return None;
    }
    let parent = folders.last().copied().unwrap_or_default();
    let in_icon_folder = ICON_FOLDERS.contains(&parent)
        || matches!(folders.as_slice(), [.., icons, "app"] if ICON_FOLDERS.contains(icons));
    let hicolor_size = match folders.as_slice() {
        [.., "hicolor", size, "apps"] => Some(size_of(size)),
        _ => None,
    };
    let (core, stem_size) = split_size(stem);
    let logo = match hicolor_size {
        Some(_) => false,
        None => kind(&core, in_icon_folder || ICON_SET_FOLDERS.contains(&parent), names)?,
    };
    Some(Rank {
        second_choice: folders.iter().any(|f| SECOND_CHOICE_FOLDERS.contains(f)),
        logo,
        outside_icon_folder: hicolor_size.is_none() && !in_icon_folder,
        size: size_penalty(stem_size.or(hicolor_size.flatten())),
        depth: folders.len(),
    })
}

/// `Some(false)` for an icon, `Some(true)` for a logo, `None` for anything else.
fn kind(core: &str, in_icon_set: bool, names: &[String]) -> Option<bool> {
    let named = |suffix: &str| names.iter().any(|n| core.strip_prefix(n.as_str()) == Some(suffix));
    if (core.is_empty() && in_icon_set)
        || ["icon", "appicon"].contains(&core)
        || named("")
        || named("icon")
        || named("appicon")
    {
        Some(false)
    } else if ["logo", "applogo"].contains(&core) || named("logo") {
        Some(true)
    } else {
        None
    }
}

/// The stem's letters and digits without its size, and the size in pixels:
/// `velotype-icon-256` is `velotypeicon` at 256, `128x128@2x` is empty at 256.
fn split_size(stem: &str) -> (String, Option<u32>) {
    let (base, scale) = match stem.rsplit_once('@') {
        Some((base, s)) => match s.strip_suffix('x').and_then(|n| n.parse::<u32>().ok()) {
            Some(n) => (base, n),
            None => (stem, 1),
        },
        None => (stem, 1),
    };
    let mut words: Vec<&str> = base.split(['-', '_', '.']).collect();
    let mut size = None;
    while let Some(px) = words.last().and_then(|w| size_of(w)) {
        size.get_or_insert(px * scale);
        words.pop();
    }
    (letters(&words.concat()), size)
}

/// `256` or `256x256` as 256.
fn size_of(word: &str) -> Option<u32> {
    let side = word.split_once('x').map_or(word, |(w, h)| if w == h { w } else { "" });
    side.parse().ok()
}

fn size_penalty(size: Option<u32>) -> u8 {
    match size {
        Some(256..=512) => 0,
        None | Some(128..=255) => 1,
        Some(513..) => 2,
        Some(_) => 3,
    }
}

fn letters(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<String> {
        list.iter().map(|p| p.to_string()).collect()
    }

    fn best(list: &[&str], names: &[&str]) -> Option<String> {
        candidates(&paths(list), names).first().map(|p| p.to_string())
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        b.extend(width.to_be_bytes());
        b.extend(height.to_be_bytes());
        b.extend([8, 6, 0, 0, 0]);
        b
    }

    #[test]
    fn a_tauri_icon_set_gives_its_256_pixel_icon() {
        let tauri = [
            "src-tauri/icons/32x32.png",
            "src-tauri/icons/128x128.png",
            "src-tauri/icons/128x128@2x.png",
            "src-tauri/icons/icon.png",
            "src-tauri/icons/icon.ico",
            "src-tauri/icons/Square44x44Logo.png",
            "src-tauri/icons/tray.png",
            "src-tauri/icons/tray-template.png",
        ];
        assert_eq!(
            best(&tauri, &["mimi"]).as_deref(),
            Some("src-tauri/icons/128x128@2x.png")
        );
    }

    #[test]
    fn an_icon_png_is_found_wherever_the_project_keeps_it() {
        assert_eq!(
            best(&["assets/icon.png", "screenshot.png"], &[]).as_deref(),
            Some("assets/icon.png")
        );
        let rustdesk = [
            "fastlane/metadata/android/en-US/images/icon.png",
            "flutter/android/app/src/main/res/mipmap-hdpi/ic_stat_logo.png",
            "res/icon.png",
            "res/mac-tray-dark-x2.png",
        ];
        assert_eq!(best(&rustdesk, &["rustdesk"]).as_deref(), Some("res/icon.png"));
    }

    #[test]
    fn a_file_named_after_the_app_counts() {
        let arke = [
            "packaging/linux/icons/arke-48.png",
            "packaging/linux/icons/arke-128.png",
            "packaging/linux/icons/arke-256.png",
        ];
        assert_eq!(
            best(&arke, &["arke"]).as_deref(),
            Some("packaging/linux/icons/arke-256.png")
        );
        let velotype = ["assets/icon/velotype-banner.png", "assets/icon/velotype-icon-256.png"];
        assert_eq!(
            best(&velotype, &["velotype"]).as_deref(),
            Some("assets/icon/velotype-icon-256.png")
        );
    }

    #[test]
    fn an_app_folder_inside_icons_is_an_icon_set() {
        let seelen = [
            "documentation/images/logo_with_margins.png",
            "src/static/icons/app/64x64.png",
            "src/static/icons/app/256x256.png",
            "src/static/icons/setup/banner.png",
            "src/static/icons/tray/256x256.png",
        ];
        assert_eq!(
            best(&seelen, &["seelen-ui"]).as_deref(),
            Some("src/static/icons/app/256x256.png")
        );
    }

    #[test]
    fn a_linux_hicolor_icon_counts() {
        let list = [
            "resources/linux/icons/hicolor/512x512/apps/com.example.Velotype.png",
            "resources/linux/icons/hicolor/256x256/apps/com.example.Velotype.png",
            "resources/linux/icons/hicolor/32x32/apps/com.example.Velotype.png",
        ];
        assert_eq!(
            best(&list, &[]).as_deref(),
            Some("resources/linux/icons/hicolor/256x256/apps/com.example.Velotype.png")
        );
    }

    #[test]
    fn an_icons_folder_beats_another_folder_at_the_same_depth() {
        let arnis = ["assets/minecraft/icon.png", "assets/icons/icon.png"];
        assert_eq!(best(&arnis, &["arnis"]).as_deref(), Some("assets/icons/icon.png"));
    }

    #[test]
    fn an_icon_beats_a_logo() {
        let list = ["assets/logo.png", "assets/icons/icon_256.png"];
        assert_eq!(best(&list, &[]).as_deref(), Some("assets/icons/icon_256.png"));
        assert_eq!(best(&["app-logo.png"], &[]).as_deref(), Some("app-logo.png"));
    }

    #[test]
    fn website_and_mobile_copies_come_last() {
        let list = ["docs/img/icon.png", "public/icon.png", "app/assets/icon.png"];
        assert_eq!(best(&list, &[]).as_deref(), Some("app/assets/icon.png"));
    }

    #[test]
    fn tests_examples_dependencies_and_other_images_are_left_out() {
        let list = [
            "node_modules/pkg/icon.png",
            "tests/fixtures/icon.png",
            "rio-window/examples/data/icon.png",
            "resources/logos/raw/old/v1/icon.png",
            "assets/partners/logos/logo.png",
            "apps/desktop/public/icons/ai/apinebula.png",
            "assets/icon-tray-source-2048.png",
            "resources/logos/raw/icon-light.png",
            "apps/desktop/resources/AppIcon.icon/Assets/image 9.png",
            "assets/icon.svg",
            "assets/icon.jpg",
        ];
        assert_eq!(best(&list, &["app"]), None);
    }

    #[test]
    fn a_usable_icon_is_a_square_png_of_64_pixels_or_more() {
        assert!(usable(&png(256, 256)));
        assert!(usable(&png(64, 64)));
        assert!(!usable(&png(32, 32)));
        assert!(!usable(&png(600, 200)));
        assert!(!usable(b"\xff\xd8\xff\xe0 a JPEG"));
        assert!(!usable(&png(256, 256)[..20]));
    }

    #[test]
    fn find_skips_candidates_that_are_not_usable_icons() {
        let list = paths(&["assets/icon.png", "assets/logo.png", "res/icon.png"]);
        let mut fetched = Vec::new();
        let found = find(
            &list,
            &[],
            |p| format!("https://raw.githubusercontent.com/o/r/HEAD/{p}"),
            |url| {
                fetched.push(url.to_string());
                Some(if url.ends_with("assets/icon.png") {
                    png(900, 300)
                } else {
                    png(256, 256)
                })
            },
        );
        assert_eq!(
            found.as_deref(),
            Some("https://raw.githubusercontent.com/o/r/HEAD/res/icon.png")
        );
        assert_eq!(fetched.len(), 2);
    }

    #[test]
    fn find_gives_up_after_a_few_tries() {
        let list = paths(&["a/icon.png", "b/icon.png", "c/icon.png", "d/icon.png"]);
        let mut tries = 0;
        let found = find(
            &list,
            &[],
            |p| p.to_string(),
            |_| {
                tries += 1;
                None
            },
        );
        assert_eq!(found, None);
        assert_eq!(tries, 3);
    }
}
