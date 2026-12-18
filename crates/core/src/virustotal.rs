//! VirusTotal results for the release files the registry offers. The
//! registry builder looks each file up by SHA-256 and keeps the result in
//! the index, so clients never call VirusTotal themselves.

#[cfg(feature = "net")]
use crate::{Result, bail, net};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "net")]
use std::time::Duration;

#[cfg(feature = "net")]
const API: &str = "https://www.virustotal.com/api/v3";

/// The largest file VirusTotal accepts.
pub const MAX_UPLOAD: u64 = 650 * 1024 * 1024;
#[cfg(feature = "net")]
const MAX_DIRECT_UPLOAD: usize = 32 * 1024 * 1024;

/// What VirusTotal knows about a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    Done(Scan),
    /// Uploaded, but not analysed yet.
    Pending,
    Unknown,
}

/// Engines other than Microsoft Defender that may flag a file before it
/// loses the badge. Generic machine-learning detections on unsigned
/// installers are common and rarely mean anything.
pub const MAX_OTHER_FLAGS: u32 = 2;

/// A finished VirusTotal analysis of one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scan {
    /// Lowercase hex, without the `sha256:` prefix.
    pub sha256: String,
    /// Engines that call the file malicious or suspicious.
    pub flagged: u32,
    /// Engines that gave a verdict.
    pub engines: u32,
    /// Microsoft Defender calls it malicious or suspicious.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub defender: bool,
}

impl Scan {
    /// A VirusTotal v3 file object (`GET /api/v3/files/{sha256}`), or `None`
    /// while its analysis has not finished.
    pub fn from_report(sha256: &str, report: &Value) -> Option<Scan> {
        let attrs = report.get("data")?.get("attributes")?;
        let results = attrs.get("last_analysis_results")?.as_object()?;
        if results.is_empty() {
            return None;
        }
        let category = |r: &Value| {
            r.get("category")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let flags = |c: &str| matches!(c, "malicious" | "suspicious");
        let verdicts: Vec<String> = results.values().map(category).collect();
        Some(Scan {
            sha256: sha256.to_ascii_lowercase(),
            flagged: verdicts.iter().filter(|c| flags(c)).count() as u32,
            engines: verdicts
                .iter()
                .filter(|c| flags(c) || matches!(c.as_str(), "undetected" | "harmless"))
                .count() as u32,
            defender: results.get("Microsoft").is_some_and(|r| flags(&category(r))),
        })
    }

    pub fn clean(&self) -> bool {
        !self.defender && self.flagged <= MAX_OTHER_FLAGS
    }

    pub fn report_url(&self) -> String {
        format!("https://www.virustotal.com/gui/file/{}/detection", self.sha256)
    }
}

#[cfg(feature = "net")]
pub fn lookup(key: &str, sha256: &str) -> Result<Lookup> {
    let resp = net::client()?
        .get(format!("{API}/files/{sha256}"))
        .header("x-apikey", key)
        .send()?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(Lookup::Unknown);
    }
    if !status.is_success() {
        bail!("VirusTotal lookup of {sha256}: HTTP {status}");
    }
    let report: Value = serde_json::from_slice(&resp.bytes()?)?;
    Ok(Scan::from_report(sha256, &report).map_or(Lookup::Pending, Lookup::Done))
}

/// Download `url` and submit it for analysis. The result is read later with [`lookup`].
#[cfg(feature = "net")]
pub fn upload(key: &str, name: &str, url: &str) -> Result<()> {
    if !url.starts_with("https://") {
        bail!("refusing non-HTTPS URL {url}");
    }
    let long = Duration::from_secs(600);
    let resp = net::client()?.get(url).timeout(long).send()?;
    if !resp.status().is_success() {
        bail!("{url}: HTTP {}", resp.status());
    }
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(resp, MAX_UPLOAD + 1), &mut bytes)?;
    if bytes.len() as u64 > MAX_UPLOAD {
        bail!("{name} is larger than VirusTotal accepts");
    }
    let target = if bytes.len() <= MAX_DIRECT_UPLOAD {
        format!("{API}/files")
    } else {
        let resp = net::client()?
            .get(format!("{API}/files/upload_url"))
            .header("x-apikey", key)
            .send()?;
        if !resp.status().is_success() {
            bail!("VirusTotal upload URL: HTTP {}", resp.status());
        }
        let v: Value = serde_json::from_slice(&resp.bytes()?)?;
        v.get("data")
            .and_then(Value::as_str)
            .ok_or_else(|| crate::Error::new("VirusTotal gave no upload URL"))?
            .to_string()
    };
    let digest = net::hex(&<sha2::Sha256 as sha2::Digest>::digest(&bytes));
    let boundary = format!("rustyard-{}", &digest[..32]);
    let safe_name: String = name.chars().filter(|c| *c != '"' && !c.is_control()).collect();
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{safe_name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(&bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let resp = net::client()?
        .post(target)
        .timeout(long)
        .header("x-apikey", key)
        .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
        .body(body)
        .send()?;
    if !resp.status().is_success() {
        bail!("VirusTotal upload of {name}: HTTP {}", resp.status());
    }
    Ok(())
}

#[cfg(not(feature = "net"))]
pub fn lookup(_key: &str, sha256: &str) -> crate::Result<Lookup> {
    crate::bail!("VirusTotal lookup of {sha256}: built without networking")
}

#[cfg(not(feature = "net"))]
pub fn upload(_key: &str, name: &str, _url: &str) -> crate::Result<()> {
    crate::bail!("VirusTotal upload of {name}: built without networking")
}

/// The hex digest of a GitHub asset digest (`sha256:<hex>`).
pub fn sha256_of(digest: &str) -> Option<&str> {
    digest
        .strip_prefix("sha256:")
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Every file in `files` (hex SHA-256) has a clean finished scan.
pub fn all_clean<'a>(mut files: impl Iterator<Item = &'a str>, scans: &[Scan]) -> bool {
    let mut any = false;
    let ok = files.all(|f| {
        any = true;
        scans.iter().any(|s| s.sha256.eq_ignore_ascii_case(f) && s.clean())
    });
    ok && any
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const HASH: &str = "f7035818b0d36f88010875dc94336eada1059e1e2953cfd967c865c2a53f1771";

    fn report(results: Value) -> Value {
        json!({ "data": { "attributes": { "last_analysis_results": results } } })
    }

    #[test]
    fn counts_verdicts_and_reads_defender() {
        let scan = Scan::from_report(
            HASH,
            &report(json!({
                "Microsoft": { "category": "undetected" },
                "Trapmine": { "category": "malicious", "result": "Suspicious.low.ml.score" },
                "Avast": { "category": "undetected" },
                "Apex": { "category": "type-unsupported" },
                "Panda": { "category": "timeout" },
            })),
        )
        .unwrap();
        assert_eq!(
            scan,
            Scan {
                sha256: HASH.into(),
                flagged: 1,
                engines: 3,
                defender: false
            }
        );
        assert!(scan.clean());
    }

    #[test]
    fn defender_alone_withholds_the_badge() {
        let scan = Scan::from_report(
            HASH,
            &report(json!({
                "Microsoft": { "category": "malicious", "result": "Trojan:Win32/Bearfoos.A!ml" },
                "Avast": { "category": "undetected" },
            })),
        )
        .unwrap();
        assert!(scan.defender);
        assert!(!scan.clean());
    }

    #[test]
    fn several_other_engines_withhold_the_badge() {
        let flagged = Scan {
            sha256: HASH.into(),
            flagged: MAX_OTHER_FLAGS + 1,
            engines: 60,
            defender: false,
        };
        assert!(!flagged.clean());
    }

    #[test]
    fn an_unfinished_analysis_is_no_scan() {
        assert_eq!(Scan::from_report(HASH, &report(json!({}))), None);
        assert_eq!(Scan::from_report(HASH, &json!({ "data": { "attributes": {} } })), None);
    }

    #[test]
    fn every_file_needs_a_clean_scan() {
        let clean = Scan {
            sha256: HASH.into(),
            flagged: 0,
            engines: 60,
            defender: false,
        };
        let other = "a5ecdd92e0579df7ee086ab6001247845d96606f93a4273ec4f9c318dc031026";
        assert!(all_clean([HASH].into_iter(), std::slice::from_ref(&clean)));
        assert!(!all_clean([HASH, other].into_iter(), std::slice::from_ref(&clean)));
        assert!(!all_clean(std::iter::empty(), std::slice::from_ref(&clean)));
    }

    #[test]
    fn reads_github_digests() {
        assert_eq!(sha256_of(&format!("sha256:{HASH}")), Some(HASH));
        assert_eq!(sha256_of("sha512:abc"), None);
        assert_eq!(sha256_of("sha256:xyz"), None);
    }
}
