//! Links to VirusTotal's page for a file. Rustyard never calls VirusTotal
//! itself; the link lets a person check a file before installing it.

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

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "f7035818b0d36f88010875dc94336eada1059e1e2953cfd967c865c2a53f1771";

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
}
