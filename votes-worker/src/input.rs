//! What a caller may send: checked here before anything is stored.

use crate::limits::MAX_BODY;
use rustyard_core::registry::normalize;
use serde::Deserialize;

const NAME_CHARS: std::ops::RangeInclusive<usize> = 2..=60;

#[derive(Deserialize)]
pub struct Vote {
    pub request: u32,
    pub device: String,
}

#[derive(Deserialize)]
pub struct NewRequest {
    pub name: String,
    pub device: String,
}

#[derive(Deserialize)]
pub struct Miss {
    pub term: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    None,
    Weak,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Weak => "weak",
        }
    }
}

/// Whether a page of the site sent this. Browsers set `Origin` themselves on
/// every call that writes, and ask before another site may send JSON, which
/// this Worker never allows.
pub fn from_the_site(site: &str, origin: Option<&str>, content_type: Option<&str>) -> bool {
    let kind = content_type.unwrap_or_default().split(';').next().unwrap_or_default();
    origin == Some(site) && kind.trim().eq_ignore_ascii_case("application/json")
}

pub fn read<'a, T: Deserialize<'a>>(body: Option<&'a [u8]>) -> Option<T> {
    serde_json::from_slice(body.filter(|b| b.len() <= MAX_BODY)?).ok()
}

/// A `crypto.randomUUID()`, lowercase.
pub fn device(id: &str) -> Option<String> {
    let parts: Vec<&str> = id.split('-').collect();
    let shaped = parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_hexdigit()));
    shaped.then(|| id.to_ascii_lowercase())
}

/// The name to show and the key that makes "VS Code" and "vscode" one
/// request. `None` for a name that is too short or long, has characters that
/// cannot be seen, or is a link or an email.
pub fn name(typed: &str) -> Option<(String, String)> {
    let name = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = name.to_lowercase();
    let refused = !NAME_CHARS.contains(&name.chars().count())
        || typed.chars().any(|c| c.is_control() || unseen(c))
        || lower.contains("://")
        || lower.contains("www.")
        || lower.contains('@');
    let key = normalize(&name);
    (!refused && !key.is_empty()).then_some((name, key))
}

/// Characters that show nothing or turn the text around them.
fn unseen(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: &str = "https://rustyard.store";

    #[test]
    fn only_the_site_may_write() {
        let json = Some("application/json");
        assert!(from_the_site(SITE, Some(SITE), json));
        assert!(from_the_site(SITE, Some(SITE), Some("Application/JSON; charset=utf-8")));
        for origin in [
            None,
            Some("null"),
            Some("https://example.com"),
            Some("https://rustyard.store.example.com"),
        ] {
            assert!(!from_the_site(SITE, origin, json), "{origin:?}");
        }
        for kind in [None, Some("text/plain"), Some("application/jsonp")] {
            assert!(!from_the_site(SITE, Some(SITE), kind), "{kind:?}");
        }
    }

    #[test]
    fn a_large_or_broken_body_is_refused() {
        assert_eq!(read::<Vote>(Some(br#"{"request":1,"device":"a"}"#)).unwrap().request, 1);
        for body in [
            &b"{"[..],
            b"[]",
            br#"{"request":-1,"device":"a"}"#,
            br#"{"request":"1","device":"a"}"#,
        ] {
            assert!(read::<Vote>(Some(body)).is_none());
        }
        let large = format!(r#"{{"term":"{}","kind":"none"}}"#, "a".repeat(MAX_BODY));
        assert!(read::<Miss>(Some(large.as_bytes())).is_none());
        assert!(read::<Miss>(None).is_none());
        assert!(read::<Miss>(Some(br#"{"term":"a","kind":"found"}"#)).is_none());
    }

    #[test]
    fn a_device_is_a_uuid() {
        let id = "3F2B8C1E-9d47-4a6b-8e15-0c7d2f9a4b63";
        assert_eq!(device(id).as_deref(), Some("3f2b8c1e-9d47-4a6b-8e15-0c7d2f9a4b63"));
        for id in [
            "",
            "3f2b8c1e",
            "3f2b8c1e-9d47-4a6b-8e15-0c7d2f9a4b6z",
            "3f2b8c1e9d474a6b8e150c7d2f9a4b63",
        ] {
            assert_eq!(device(id), None, "{id}");
        }
    }

    #[test]
    fn spellings_of_one_program_share_a_key() {
        let key = |typed: &str| name(typed).map(|(_, key)| key);
        assert_eq!(key("VS Code"), key("vscode"));
        assert_eq!(
            name("  Adobe   Illustrator "),
            Some(("Adobe Illustrator".into(), "adobeillustrator".into()))
        );
        for typed in [
            "Paint.NET",
            "draw.io",
            "Notepad++",
            "C#",
            "微信",
            "Яндекс",
            "<script>alert(1)</script>",
            r#""Quoted""#,
        ] {
            assert!(name(typed).is_some(), "{typed}");
        }
    }

    #[test]
    fn links_and_names_nobody_can_read_are_refused() {
        for typed in [
            "",
            "a",
            &"a".repeat(61),
            "🎨🎨",
            "+-+-",
            "https://example.com",
            "www.example.com",
            "me@example.com",
            "Blen\u{0}der",
            "Blen\nder",
            "\u{202e}rednelB",
            "Blen\u{200b}der",
        ] {
            assert_eq!(name(typed), None, "{typed:?}");
        }
    }
}
