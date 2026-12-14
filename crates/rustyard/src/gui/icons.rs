//! Application logos. The registry gives each app an optional logo URL
//! (its organisation's avatar or a square image in its repository). Logos
//! are fetched once, shrunk to a small square and kept in the cache
//! folder, so later starts work offline and never decode a large image.

use iced::widget::image::Handle;
use rustyard_core::net;
use rustyard_core::paths::Paths;
use rustyard_core::registry::Index;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

const SIZE: u32 = 96;
const MAX_DOWNLOAD: u64 = 4 * 1024 * 1024;

fn cache_file(paths: &Paths, url: &str) -> PathBuf {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    paths.cache.join("icons").join(format!("{:016x}.png", h.finish()))
}

fn load_one(paths: &Paths, url: &str) -> Option<Handle> {
    let file = cache_file(paths, url);
    let img = match ::image::open(&file) {
        Ok(i) => i,
        Err(_) => {
            let bytes = net::get_bytes(url, MAX_DOWNLOAD).ok()?;
            let img = ::image::load_from_memory(&bytes).ok()?.resize_to_fill(
                SIZE,
                SIZE,
                ::image::imageops::FilterType::Triangle,
            );
            let _ = std::fs::create_dir_all(file.parent()?);
            let tmp = file.with_extension("tmp");
            if img.save_with_format(&tmp, ::image::ImageFormat::Png).is_ok() {
                let _ = std::fs::rename(&tmp, &file);
            }
            img
        }
    };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some(Handle::from_rgba(w, h, rgba.into_raw()))
}

/// Load every logo the index names, a few at a time. Missing or broken
/// logos are skipped: the app falls back to its monogram.
pub fn load(paths: &Paths, index: &Index) -> Vec<(String, Handle)> {
    let wanted: Vec<(String, String)> = index
        .apps
        .iter()
        .filter_map(|a| a.meta.icon.clone().map(|u| (a.id().to_string(), u)))
        .collect();
    let mut out = Vec::new();
    for chunk in wanted.chunks(8) {
        std::thread::scope(|s| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|(id, url)| s.spawn(move || load_one(paths, url).map(|h| (id.clone(), h))))
                .collect();
            out.extend(handles.into_iter().filter_map(|h| h.join().ok().flatten()));
        });
    }
    out
}
