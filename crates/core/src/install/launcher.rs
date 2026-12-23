//! The Linux menu entry (`.desktop` file) of an installed app. Its icon and
//! menu categories come from the files the app ships.

use crate::archive::Extracted;
use crate::manifest::Manifest;
use crate::oxidize::desktop_entry_lines;
use std::fs;
use std::path::{Component, Path};

/// The entry that starts `program`; it and `files` are relative to `installed`.
pub(super) fn text(manifest: &Manifest, installed: &Path, program: &Path, files: &[Extracted]) -> String {
    let shipped = shipped_entry(installed, program, files);
    let value = |key: &str| shipped.as_deref().and_then(|entry| value(entry, key));
    let categories = value("Categories")
        .filter(|c| are_categories(c))
        .unwrap_or_else(|| menu_category(manifest.category.as_deref()));
    let mut text = format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec=\"{}\"\nTerminal=false\nComment=Installed by Rustyard\nCategories={categories}\n",
        manifest.name.replace(['\n', '\r'], " "),
        installed
            .join(program)
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace('"', "\\\""),
    );
    if let Some(icon) = icon(files, value("Icon").map(icon_name), &manifest.id) {
        let icon = installed.join(icon);
        if let Some(path) = icon.to_str().filter(|p| !p.contains(char::is_control)) {
            text.push_str(&format!("Icon={}\n", path.replace('\\', "\\\\")));
        }
    }
    text
}

fn shipped_entry(installed: &Path, program: &Path, files: &[Extracted]) -> Option<String> {
    files
        .iter()
        .filter(|f| f.path.extension().is_some_and(|x| x == "desktop"))
        .filter_map(|f| fs::read_to_string(installed.join(&f.path)).ok())
        .find(|entry| starts(entry, program))
}

fn starts(entry: &str, program: &Path) -> bool {
    value(entry, "Exec")
        .and_then(command)
        .is_some_and(|command| Path::new(command).file_name() == program.file_name())
}

fn command(exec: &str) -> Option<&str> {
    match exec.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next(),
        None => exec.split_whitespace().next(),
    }
}

fn icon_name(icon: &str) -> &str {
    let name = icon.rsplit('/').next().unwrap_or(icon);
    [".png", ".svg"]
        .iter()
        .find_map(|extension| name.strip_suffix(extension))
        .unwrap_or(name)
}

fn value<'a>(entry: &'a str, key: &str) -> Option<&'a str> {
    desktop_entry_lines(entry)
        .filter_map(|line| line.split_once('='))
        .find(|(k, _)| k.trim_end() == key)
        .map(|(_, v)| v.trim_start())
}

fn are_categories(s: &str) -> bool {
    s.ends_with(';')
        && s.trim_end_matches(';')
            .split(';')
            .all(|c| !c.is_empty() && c.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

fn menu_category(category: Option<&str>) -> &'static str {
    match category {
        Some("development") => "Development;",
        Some("games") => "Game;",
        Some("server" | "social") => "Network;",
        Some("system") => "System;",
        _ => "Utility;",
    }
}

/// The sharpest icon called `named`, or else `id`, or else the only one in
/// the app's icon theme folder.
fn icon<'a>(files: &'a [Extracted], named: Option<&str>, id: &str) -> Option<&'a Path> {
    let icons: Vec<&Path> = files.iter().map(|f| f.path.as_path()).filter(|p| is_icon(p)).collect();
    let called = |name: &str| {
        icons
            .iter()
            .copied()
            .filter(|p| p.file_stem().is_some_and(|s| s == name))
            .max_by_key(|p| sharpness(p))
    };
    named.and_then(called).or_else(|| called(id)).or_else(|| {
        let first = icons.first()?.file_stem()?;
        icons
            .iter()
            .all(|p| p.file_stem() == Some(first))
            .then(|| called(first.to_str()?))
            .flatten()
    })
}

fn is_icon(path: &Path) -> bool {
    let within = |folder: &str| path.components().any(|c| c == Component::Normal(folder.as_ref()));
    path.extension().is_some_and(|x| x == "png" || x == "svg")
        && within("hicolor")
        && within("apps")
        && !within("symbolic")
}

fn sharpness(path: &Path) -> u32 {
    if path.extension().is_some_and(|x| x == "svg") {
        return u32::MAX;
    }
    path.components()
        .filter_map(|c| c.as_os_str().to_str()?.split_once('x')?.0.parse().ok())
        .max()
        .unwrap_or(0)
}
