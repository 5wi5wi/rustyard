//! VirusTotal. Clients only link to a file's page. The registry's review of
//! a newly submitted app looks its files up and uploads unknown ones.

#[cfg(feature = "net")]
use crate::net;
use crate::{Result, bail};
use serde_json::Value;
use std::collections::BTreeMap;
#[cfg(feature = "net")]
use std::time::Duration;

#[cfg(feature = "net")]
const API: &str = "https://www.virustotal.com/api/v3";

/// The largest file VirusTotal accepts.
pub const MAX_UPLOAD: u64 = 650 * 1024 * 1024;
#[cfg(feature = "net")]
const MAX_DIRECT_UPLOAD: usize = 32 * 1024 * 1024;

/// Engines other than Microsoft Defender that may flag a file before a
/// review asks a maintainer to look. Generic machine-learning detections on
/// unsigned installers are common and rarely mean anything.
pub const MAX_OTHER_FLAGS: u32 = 2;

/// VirusTotal's page for a file: its report, or an offer to scan it.
pub fn report_url(sha256: &str) -> String {
    format!("https://www.virustotal.com/gui/file/{}", sha256.to_ascii_lowercase())
}

/// The hex digest of a GitHub asset digest (`sha256:<hex>`).
pub fn sha256_of(digest: &str) -> Option<&str> {
    digest
        .strip_prefix("sha256:")
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// What VirusTotal knows about a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    Done(Scan),
    /// Uploaded, but not analysed yet.
    Pending,
    Unknown,
}

/// A finished VirusTotal analysis of one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    /// Lowercase hex.
    pub sha256: String,
    /// Engines that call the file malicious or suspicious.
    pub flagged: u32,
    /// Engines that gave a verdict.
    pub engines: u32,
    /// Microsoft Defender calls it malicious or suspicious.
    pub defender: bool,
    /// What each engine that flags it calls it, by engine.
    pub flagged_by: BTreeMap<String, String>,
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
        let flagged_by = results
            .iter()
            .filter(|(_, r)| flags(&category(r)))
            .map(|(name, r)| {
                let label = r.get("result").and_then(Value::as_str).unwrap_or("unnamed");
                (engine_name(name), label.to_string())
            })
            .collect();
        Some(Scan {
            sha256: sha256.to_ascii_lowercase(),
            flagged: verdicts.iter().filter(|c| flags(c)).count() as u32,
            engines: verdicts
                .iter()
                .filter(|c| flags(c) || matches!(c.as_str(), "undetected" | "harmless"))
                .count() as u32,
            defender: results.get("Microsoft").is_some_and(|r| flags(&category(r))),
            flagged_by,
        })
    }

    pub fn only_defender(&self) -> bool {
        self.defender && self.flagged == 1
    }

    pub fn clean(&self) -> bool {
        !self.defender && self.flagged <= MAX_OTHER_FLAGS
    }
}

fn engine_name(key: &str) -> String {
    match key {
        "Microsoft" => "Microsoft Defender".to_string(),
        other => other.to_string(),
    }
}

/// An HTTPS file, read whole, no larger than VirusTotal accepts.
#[cfg(feature = "net")]
pub fn download(url: &str) -> Result<Vec<u8>> {
    if !url.starts_with("https://") {
        bail!("refusing non-HTTPS URL {url}");
    }
    let resp = net::client()?.get(url).timeout(Duration::from_secs(600)).send()?;
    if !resp.status().is_success() {
        bail!("{url}: HTTP {}", resp.status());
    }
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(resp, MAX_UPLOAD + 1), &mut bytes)?;
    if bytes.len() as u64 > MAX_UPLOAD {
        bail!("{url} is larger than VirusTotal accepts");
    }
    Ok(bytes)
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

/// Submit a file for analysis. The result is read later with [`lookup`].
#[cfg(feature = "net")]
pub fn upload(key: &str, name: &str, bytes: &[u8]) -> Result<()> {
    let long = Duration::from_secs(600);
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
    let digest = net::hex(&<sha2::Sha256 as sha2::Digest>::digest(bytes));
    let boundary = format!("rustyard-{}", &digest[..32]);
    let safe_name: String = name.chars().filter(|c| *c != '"' && !c.is_control()).collect();
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{safe_name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(bytes);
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
pub fn download(url: &str) -> Result<Vec<u8>> {
    bail!("{url}: built without networking")
}

#[cfg(not(feature = "net"))]
pub fn lookup(_key: &str, sha256: &str) -> Result<Lookup> {
    bail!("VirusTotal lookup of {sha256}: built without networking")
}

#[cfg(not(feature = "net"))]
pub fn upload(_key: &str, name: &str, _bytes: &[u8]) -> Result<()> {
    bail!("VirusTotal upload of {name}: built without networking")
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
    fn reads_github_digests() {
        assert_eq!(sha256_of(&format!("sha256:{HASH}")), Some(HASH));
        assert_eq!(sha256_of("sha512:abc"), None);
        assert_eq!(sha256_of("sha256:xyz"), None);
    }

    #[test]
    fn links_to_the_file() {
        assert_eq!(
            report_url(&HASH.to_uppercase()),
            format!("https://www.virustotal.com/gui/file/{HASH}")
        );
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
                defender: false,
                flagged_by: BTreeMap::from([("Trapmine".into(), "Suspicious.low.ml.score".into())]),
            }
        );
        assert!(scan.clean());
    }

    #[test]
    fn defender_or_several_engines_are_not_clean() {
        let scan = Scan::from_report(
            HASH,
            &report(json!({
                "Microsoft": { "category": "malicious", "result": "Trojan:Win32/Bearfoos.A!ml" },
                "Avast": { "category": "undetected" },
            })),
        )
        .unwrap();
        assert!(scan.defender && !scan.clean());
        assert_eq!(scan.flagged_by["Microsoft Defender"], "Trojan:Win32/Bearfoos.A!ml");
        let many = Scan {
            sha256: HASH.into(),
            flagged: MAX_OTHER_FLAGS + 1,
            engines: 60,
            defender: false,
            flagged_by: BTreeMap::new(),
        };
        assert!(!many.clean());
    }

    #[test]
    fn an_unfinished_analysis_is_no_scan() {
        assert_eq!(Scan::from_report(HASH, &report(json!({}))), None);
        assert_eq!(Scan::from_report(HASH, &json!({ "data": { "attributes": {} } })), None);
    }
}
