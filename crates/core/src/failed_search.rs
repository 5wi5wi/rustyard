//! Which searches that found nothing rustyard.store counts. The page checks
//! before it sends one and the Worker (`votes-worker/`) before it stores one.

const MIN_CHARS: usize = 2;
const MAX_CHARS: usize = 40;
const MAX_WORDS: usize = 4;
const DIGITS_IN_A_ROW: usize = 5;

/// The term as it is counted: lowercase, with single spaces. `None` for one
/// that may say something about a person: an email, an address, a path, a
/// long number or a sentence.
pub fn countable(typed: &str) -> Option<String> {
    if typed.chars().any(|c| c.is_control() || matches!(c, '@' | '/' | '\\')) {
        return None;
    }
    let term = typed.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let chars = term.chars().count();
    if !(MIN_CHARS..=MAX_CHARS).contains(&chars) || term.split(' ').count() > MAX_WORDS {
        return None;
    }
    let long_number = term
        .split(|c: char| !c.is_numeric())
        .any(|run| run.chars().count() >= DIGITS_IN_A_ROW);
    (!long_number).then_some(term)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_names_are_counted_in_one_form() {
        assert_eq!(countable("  Blender ").as_deref(), Some("blender"));
        assert_eq!(
            countable("Adobe   After Effects").as_deref(),
            Some("adobe after effects")
        );
        assert_eq!(countable("7zip 2026").as_deref(), Some("7zip 2026"));
        assert_eq!(countable("Паинт").as_deref(), Some("паинт"));
        assert_eq!(countable(&"a".repeat(40)).map(|t| t.len()), Some(40));
    }

    #[test]
    fn what_may_be_personal_is_never_counted() {
        for typed in [
            "",
            " ",
            "a",
            &"a".repeat(41),
            "one two three four five",
            "me@example.com",
            "https://example.com",
            "example.com/page",
            r"C:\Users",
            "call 12345678",
            "id12345",
            "٠١٢٣٤",
            "two\nlines",
            "\u{1b}[31mred",
        ] {
            assert_eq!(countable(typed), None, "{typed:?}");
        }
    }
}
