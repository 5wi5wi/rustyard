//! Application logos. The registry gives each app an optional logo URL
//! (its organisation's avatar or a square image in its repository). Logos
//! are fetched once, shrunk to a small square and kept in the cache
//! folder, so later starts work offline and never decode a large image.
//! Many apps share a logo (their organisation's avatar), so logos are
//! loaded and held once per URL, not once per app.

use iced::widget::image::Handle;
use rustyard_core::net;
use rustyard_core::paths::Paths;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const SIZE: u32 = 96;
const MAX_DOWNLOAD: u64 = 4 * 1024 * 1024;
/// How long a logo that could not be fetched or read is left alone, so a
/// broken link costs one request a day rather than one every start.
const RETRY_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

fn cache_file(paths: &Paths, url: &str) -> PathBuf {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    paths.cache.join("icons").join(format!("{:016x}.png", h.finish()))
}

/// Next to the logo's cache file: the logo failed recently.
fn failed_marker(file: &Path) -> PathBuf {
    file.with_extension("failed")
}

fn failed_recently(marker: &Path) -> bool {
    std::fs::metadata(marker)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < RETRY_AFTER))
}

/// Write `img` to `file` through a temporary file of its own, so two
/// writers (another Rustyard, say) never interleave in the same file.
fn save(img: &::image::DynamicImage, file: &Path) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let Some(dir) = file.parent() else { return };
    let _ = std::fs::create_dir_all(dir);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let tmp = file.with_extension(format!("{}-{n}.tmp", std::process::id()));
    if img.save_with_format(&tmp, ::image::ImageFormat::Png).is_ok() && std::fs::rename(&tmp, file).is_ok() {
        return;
    }
    let _ = std::fs::remove_file(&tmp);
}

fn fetch(url: &str) -> Result<::image::DynamicImage, String> {
    let bytes = net::get_bytes(url, MAX_DOWNLOAD).map_err(|e| e.0)?;
    let img = ::image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    Ok(img.resize_to_fill(SIZE, SIZE, ::image::imageops::FilterType::Triangle))
}

fn load_one(paths: &Paths, url: &str) -> Option<Handle> {
    let file = cache_file(paths, url);
    let img = match ::image::open(&file) {
        Ok(i) => i,
        Err(_) => {
            let marker = failed_marker(&file);
            if failed_recently(&marker) {
                return None;
            }
            match fetch(url) {
                Ok(img) => {
                    save(&img, &file);
                    let _ = std::fs::remove_file(&marker);
                    img
                }
                // No connection says nothing about the logo: try it again
                // next start. A server's refusal or an unreadable image does.
                Err(e) if e.starts_with("network error") => return None,
                Err(_) => {
                    let _ = std::fs::create_dir_all(file.parent()?);
                    let _ = std::fs::write(&marker, b"");
                    return None;
                }
            }
        }
    };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some(Handle::from_rgba(w, h, rgba.into_raw()))
}

/// Load the logos at `urls` (each once), a few at a time. Missing or
/// broken logos are left out: their apps fall back to a monogram.
pub fn load(paths: &Paths, urls: &[String]) -> Vec<(String, Handle)> {
    let mut out = Vec::new();
    for chunk in urls.chunks(8) {
        std::thread::scope(|s| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|url| s.spawn(move || load_one(paths, url).map(|h| (url.clone(), h))))
                .collect();
            out.extend(handles.into_iter().filter_map(|h| h.join().ok().flatten()));
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(tag: &str) -> Paths {
        let dir = std::env::temp_dir().join(format!(
            "rustyard-icons-{tag}-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        Paths::under(dir)
    }

    #[test]
    fn a_recent_failure_is_not_fetched_again() {
        let p = paths("failed");
        // Not https, so a fetch would fail at once; the marker must stop it
        // from being tried at all, and a fresh one is written by a failure.
        let url = "http://example.invalid/logo.png";
        let marker = failed_marker(&cache_file(&p, url));
        assert!(load_one(&p, url).is_none());
        assert!(failed_recently(&marker), "a refused logo is remembered");
        let old = std::time::SystemTime::now() - RETRY_AFTER - Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&marker)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert!(!failed_recently(&marker), "and tried again after a day");
        let _ = std::fs::remove_dir_all(&p.data);
    }

    #[test]
    fn a_cached_logo_loads_without_the_network() {
        let p = paths("cached");
        let url = "https://example.invalid/logo.png";
        let file = cache_file(&p, url);
        save(&::image::DynamicImage::new_rgba8(SIZE, SIZE), &file);
        assert!(file.exists());
        let leftovers = std::fs::read_dir(file.parent().unwrap()).unwrap().count();
        assert_eq!(leftovers, 1, "no temporary file is left behind");
        let got = load(&p, &[url.to_string()]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, url);
        let _ = std::fs::remove_dir_all(&p.data);
    }
}
