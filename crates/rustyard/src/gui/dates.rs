//! Dates as the window writes them: "Dec 21, 2026".

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The day of an RFC 3339 timestamp or a `YYYY-MM-DD` date. `None` when it is
/// neither.
pub(super) fn day(stamp: &str) -> Option<String> {
    let date = stamp.get(..10)?;
    let number = |from: usize, to: usize| -> Option<usize> {
        let digits = &date.as_bytes()[from..to];
        digits
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| digits.iter().fold(0, |n, d| n * 10 + usize::from(d - b'0')))
    };
    let dashes = [4, 7].iter().all(|i| date.as_bytes()[*i] == b'-');
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let name = MONTHS.get(month.checked_sub(1)?)?;
    (dashes && (1..=31).contains(&day)).then(|| format!("{name} {day}, {year}"))
}

/// `s` with each `YYYY-MM-DD` in it written as [`day`] does. One that is part
/// of a longer word, as in a file's name, stays.
pub(super) fn in_text(s: &str) -> String {
    let part_of_word = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '/' | '.');
    let mut out = String::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let starts_word = !out.ends_with(part_of_word);
        let ends_word = || !rest[10..].starts_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '/'));
        match day(rest).filter(|_| starts_word && ends_word()) {
            Some(date) => {
                out.push_str(&date);
                rest = &rest[10..];
            }
            None => {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_reads_month_day_and_year() {
        assert_eq!(day("2026-12-21T09:30:00Z").as_deref(), Some("Dec 21, 2026"));
        assert_eq!(day("2026-01-05").as_deref(), Some("Jan 5, 2026"));
    }

    #[test]
    fn a_malformed_date_is_none() {
        for bad in [
            "",
            "yesterday",
            "2026-12",
            "2026-13-01",
            "2026-00-10",
            "2026-12-00",
            "2026-12-32",
            "2026/12/21",
            "2026-1é-21",
            "+026-12-21",
        ] {
            assert_eq!(day(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_whole_dates_in_a_sentence_are_rewritten() {
        assert_eq!(
            in_text("Started on macOS (2026-12-18). Seen “2026-12-19”, checked 2026-12-20."),
            "Started on macOS (Dec 18, 2026). Seen “Dec 19, 2026”, checked Dec 20, 2026."
        );
        for same in [
            "tool-2026-12-18.zip",
            "v2026-12-18",
            "2026-12-18-nightly",
            "é 2026-99-18",
        ] {
            assert_eq!(in_text(same), same);
        }
    }
}
