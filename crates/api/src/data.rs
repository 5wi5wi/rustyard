//! Whether a newly fetched `index.json` may replace the copy in use.
//!
//! The Worker keeps the last good index. A new one is refused when it is too
//! large, fails the checks the CLI applies to a downloaded index, is older
//! than the copy in use, or lost more than half of its apps or programs: a
//! registry does not shrink like that, a broken build does.

use rustyard_core::registry::Index;

/// The index is under 1 MB; anything far larger is not the registry.
pub const MAX_BYTES: usize = 16 * 1024 * 1024;

pub fn accept(bytes: &[u8], previous: Option<&Index>) -> Result<Index, String> {
    if bytes.len() > MAX_BYTES {
        return Err(format!("index.json is larger than {MAX_BYTES} bytes"));
    }
    let index = Index::parse(bytes).map_err(|e| e.to_string())?;
    if let Some(p) = previous {
        shrunk("apps", index.apps.len(), p.apps.len())?;
        shrunk("programs", index.incumbents.len(), p.incumbents.len())?;
        // RFC 3339 times in UTC compare as text.
        if index.generated_at < p.generated_at {
            return Err(format!(
                "index.json from {} is older than the copy in use ({})",
                index.generated_at, p.generated_at
            ));
        }
    }
    Ok(index)
}

fn shrunk(what: &str, now: usize, before: usize) -> Result<(), String> {
    if now * 2 < before {
        return Err(format!("index.json went from {before} to {now} {what}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustyard_core::registry::BUNDLED;
    use serde_json::Value;

    fn bundled() -> Value {
        serde_json::from_str(BUNDLED).unwrap()
    }

    fn bytes(v: &Value) -> Vec<u8> {
        serde_json::to_vec(v).unwrap()
    }

    #[test]
    fn a_normal_update_is_accepted() {
        let old = accept(BUNDLED.as_bytes(), None).unwrap();
        let mut v = bundled();
        v["generated_at"] = "2999-01-01T00:00:00Z".into();
        v["apps"].as_array_mut().unwrap().pop();
        let new = accept(&bytes(&v), Some(&old)).unwrap();
        assert_eq!(new.apps.len(), old.apps.len() - 1);
    }

    #[test]
    fn a_broken_shrunk_older_or_huge_index_is_refused() {
        let old = accept(BUNDLED.as_bytes(), None).unwrap();

        assert!(accept(b"{not json", Some(&old)).is_err());

        let mut broken = bundled();
        broken["apps"][0]["manifest"]["repository"] = "http://example.com/x".into();
        assert!(
            accept(&bytes(&broken), Some(&old)).is_err(),
            "a manifest that fails validation"
        );

        let mut schema = bundled();
        schema["schema"] = 2.into();
        assert!(accept(&bytes(&schema), None).is_err());

        let mut shrunk = bundled();
        shrunk["generated_at"] = "2999-01-01T00:00:00Z".into();
        shrunk["apps"].as_array_mut().unwrap().truncate(3);
        let err = accept(&bytes(&shrunk), Some(&old)).unwrap_err();
        assert!(err.contains("apps"), "{err}");

        let mut older = bundled();
        older["generated_at"] = "2000-01-01T00:00:00Z".into();
        assert!(accept(&bytes(&older), Some(&old)).unwrap_err().contains("older"));

        let huge = vec![b' '; MAX_BYTES + 1];
        assert!(accept(&huge, None).unwrap_err().contains("larger"));
    }
}
