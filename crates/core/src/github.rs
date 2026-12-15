//! The few GitHub REST calls Rustyard makes. Clients normally need none of
//! them: the registry index already carries release data. They are used by
//! the registry builder in CI, and by the client only when an index entry
//! has no release data. `GITHUB_TOKEN` / `GH_TOKEN` raise the rate limit
//! but are never required.

use crate::assets::Asset;
use crate::{Result, bail, net};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::time::Duration;

const API: &str = "https://api.github.com";

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub digest: Option<String>,
}

impl Release {
    pub fn assets(&self) -> Vec<Asset> {
        self.assets
            .iter()
            .map(|a| Asset {
                name: a.name.clone(),
                url: a.browser_download_url.clone(),
                size: a.size,
                digest: a.digest.clone(),
            })
            .collect()
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Repo {
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub stargazers_count: u64,
    #[serde(default)]
    pub license: Option<License>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub fork: bool,
    #[serde(default)]
    pub pushed_at: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    pub default_branch: String,
    #[serde(default)]
    pub homepage: Option<String>,
    pub html_url: String,
    pub owner: Owner,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Owner {
    pub id: u64,
    /// `User` or `Organization`.
    #[serde(rename = "type", default)]
    pub kind: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct License {
    #[serde(default)]
    pub spdx_id: Option<String>,
}

fn token() -> Option<String> {
    ["GITHUB_TOKEN", "GH_TOKEN"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
}

/// GET a GitHub API path. `Ok(None)` for 404.
fn api<T: DeserializeOwned>(path: &str) -> Result<Option<T>> {
    let mut req = net::client()?
        .get(format!("{API}{path}"))
        .timeout(Duration::from_secs(30))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(t) = token() {
        req = req.bearer_auth(t);
    }
    let resp = req.send()?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let remaining = resp
            .headers()
            .get("x-ratelimit-remaining")
            .and_then(|v| v.to_str().ok());
        if remaining == Some("0") {
            bail!("GitHub's rate limit for anonymous requests is used up; try again later");
        }
    }
    if !status.is_success() {
        bail!("GitHub API {path}: HTTP {status}");
    }
    Ok(Some(serde_json::from_slice(&resp.bytes()?)?))
}

pub fn repo(owner: &str, name: &str) -> Result<Option<Repo>> {
    api(&format!("/repos/{owner}/{name}"))
}

/// Latest stable (non-draft, non-prerelease) release. Projects often publish
/// a release minutes before its files are uploaded, so one without files
/// gives way to the newest stable release that has some.
pub fn latest_release(owner: &str, name: &str) -> Result<Option<Release>> {
    let latest: Option<Release> = api(&format!("/repos/{owner}/{name}/releases/latest"))?;
    if latest.as_ref().is_none_or(|r| !r.assets.is_empty()) {
        return Ok(latest);
    }
    let recent: Vec<Release> = api(&format!("/repos/{owner}/{name}/releases?per_page=10"))?.unwrap_or_default();
    Ok(newest_with_files(recent).or(latest))
}

fn newest_with_files(releases: Vec<Release>) -> Option<Release> {
    releases
        .into_iter()
        .find(|r| !r.draft && !r.prerelease && !r.assets.is_empty())
}

/// Bytes of code per language.
pub fn languages(owner: &str, name: &str) -> Result<BTreeMap<String, u64>> {
    Ok(api(&format!("/repos/{owner}/{name}/languages"))?.unwrap_or_default())
}

/// A file from the default branch, or `None` if it does not exist.
pub fn raw_file(owner: &str, name: &str, branch: &str, path: &str) -> Result<Option<String>> {
    let url = format!("https://raw.githubusercontent.com/{owner}/{name}/{branch}/{path}");
    let resp = net::client()?.get(&url).timeout(Duration::from_secs(30)).send()?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        bail!("{url}: HTTP {}", resp.status());
    }
    Ok(Some(resp.text()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_without_files_gives_way_to_the_previous_one() {
        let file = r#"[{"name":"a.zip","browser_download_url":"https://example.com/a.zip"}]"#;
        let json = format!(
            r#"[{{"tag_name":"v3","assets":[]}},
                {{"tag_name":"v3-rc","prerelease":true,"assets":{file}}},
                {{"tag_name":"v2","assets":{file}}}]"#
        );
        let releases = serde_json::from_str(&json).unwrap();
        assert_eq!(newest_with_files(releases).unwrap().tag_name, "v2");
    }
}
