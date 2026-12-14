//! HTTPS-only networking. Redirects to plain HTTP are refused.

use crate::{Error, Result, bail};
use reqwest::blocking::Client;
use reqwest::header::{ETAG, IF_NONE_MATCH};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

pub const USER_AGENT: &str = concat!("rustyard/", env!("CARGO_PKG_VERSION"));

pub fn client() -> Result<&'static Client> {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    if let Some(c) = CLIENT.get() {
        return Ok(c);
    }
    let c = Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(15))
        .timeout(None)
        .https_only(true)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.url().scheme() != "https" {
                attempt.error("refusing a redirect to a non-HTTPS URL")
            } else if attempt.previous().len() > 10 {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .build()?;
    Ok(CLIENT.get_or_init(|| c))
}

fn check_https(url: &str) -> Result<()> {
    if !url.starts_with("https://") {
        bail!("refusing non-HTTPS URL {url}");
    }
    Ok(())
}

pub fn get_text(url: &str) -> Result<String> {
    check_https(url)?;
    let resp = client()?.get(url).timeout(Duration::from_secs(60)).send()?;
    if !resp.status().is_success() {
        bail!("{url}: HTTP {}", resp.status());
    }
    // Checksum files and registry indexes are small; refuse anything huge.
    let mut body = String::new();
    resp.take(32 * 1024 * 1024).read_to_string(&mut body)?;
    Ok(body)
}

/// GET a small binary resource such as a logo, capped at `max` bytes.
pub fn get_bytes(url: &str, max: u64) -> Result<Vec<u8>> {
    check_https(url)?;
    let resp = client()?.get(url).timeout(Duration::from_secs(30)).send()?;
    if !resp.status().is_success() {
        bail!("{url}: HTTP {}", resp.status());
    }
    let mut body = Vec::new();
    resp.take(max + 1).read_to_end(&mut body)?;
    if body.len() as u64 > max {
        bail!("{url}: larger than {max} bytes");
    }
    Ok(body)
}

pub enum Fetched {
    NotModified,
    Body { bytes: Vec<u8>, etag: Option<String> },
}

/// GET with `If-None-Match`, for incremental registry synchronisation.
pub fn get_if_changed(url: &str, etag: Option<&str>) -> Result<Fetched> {
    check_https(url)?;
    let mut req = client()?.get(url).timeout(Duration::from_secs(60));
    if let Some(tag) = etag {
        req = req.header(IF_NONE_MATCH, tag);
    }
    let resp = req.send()?;
    if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(Fetched::NotModified);
    }
    if !resp.status().is_success() {
        bail!("{url}: HTTP {}", resp.status());
    }
    let etag = resp
        .headers()
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let mut bytes = Vec::new();
    resp.take(64 * 1024 * 1024).read_to_end(&mut bytes)?;
    Ok(Fetched::Body { bytes, etag })
}

/// Stream `url` into `dest`, hashing as it goes. Returns the SHA-256 hex.
/// `progress(done, total)` is called as data arrives (`total` 0 if unknown).
pub fn download(url: &str, dest: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<String> {
    check_https(url)?;
    let mut resp = client()?.get(url).send()?;
    if !resp.status().is_success() {
        bail!("download failed: HTTP {} for {url}", resp.status());
    }
    let total = resp.content_length().unwrap_or(0);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::File::create(dest)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        let n = resp
            .read(&mut buf)
            .map_err(|e| Error::new(format!("download interrupted: {e}")))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n])?;
        done += n as u64;
        progress(done, total);
    }
    file.sync_all()?;
    if total != 0 && done != total {
        bail!("download incomplete: got {done} of {total} bytes");
    }
    Ok(hex(&hasher.finalize()))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}
