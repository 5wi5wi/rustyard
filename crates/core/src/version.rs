//! Version comparison for release tags such as `v1.2.3`, `14.1.1`,
//! `jj-v0.24.0` or `2.0.0-rc.1`. Deterministic and dependency-free.

use std::cmp::Ordering;

/// "Zed 1.2.0", or just "Zed" when a package manager decides the version.
pub fn titled(name: &str, tag: &str) -> String {
    format!("{name} {}", display(tag)).trim_end().to_string()
}

#[derive(Debug, PartialEq, Eq)]
struct Parsed {
    nums: Vec<u64>,
    pre: Option<String>,
}

fn parse(tag: &str) -> Option<Parsed> {
    let start = tag.find(|c: char| c.is_ascii_digit())?;
    let rest = &tag[start..];
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    let nums: Vec<u64> = rest[..end]
        .split('.')
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap_or(u64::MAX))
        .collect();
    let suffix = rest[end..].trim_start_matches(['-', '+', '_']);
    // Build metadata ("+build") is not a pre-release.
    let pre = if suffix.is_empty() || rest[end..].starts_with('+') {
        None
    } else {
        Some(suffix.to_lowercase())
    };
    Some(Parsed { nums, pre })
}

/// Normalised display form: tag without a leading `v`.
pub fn display(tag: &str) -> &str {
    tag.strip_prefix('v').unwrap_or(tag)
}

pub fn compare(a: &str, b: &str) -> Ordering {
    match (parse(a), parse(b)) {
        (Some(pa), Some(pb)) => {
            let len = pa.nums.len().max(pb.nums.len());
            for i in 0..len {
                let x = pa.nums.get(i).copied().unwrap_or(0);
                let y = pb.nums.get(i).copied().unwrap_or(0);
                match x.cmp(&y) {
                    Ordering::Equal => {}
                    o => return o,
                }
            }
            match (&pa.pre, &pb.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(x), Some(y)) => x.cmp(y),
            }
        }
        _ => a.cmp(b),
    }
}

/// True when `latest` is a strictly newer version than `installed`.
pub fn is_newer(latest: &str, installed: &str) -> bool {
    compare(latest, installed) == Ordering::Greater
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering() {
        assert!(is_newer("v1.2.4", "1.2.3"));
        assert!(is_newer("14.1.1", "14.1.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("1.0.0", "1.0.0-rc.1"));
        assert!(!is_newer("1.0.0", "v1.0.0"));
        assert!(!is_newer("1.0", "1.0.0"));
        assert!(is_newer("jj-v0.25.0", "jj-v0.24.0"));
        assert!(!is_newer("1.0.0+build5", "1.0.0"));
    }

    #[test]
    fn display_strips_v() {
        assert_eq!(display("v1.2"), "1.2");
        assert_eq!(display("1.2"), "1.2");
    }
}
