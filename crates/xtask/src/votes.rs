use rustyard_core::registry::normalize;
use std::path::Path;
use std::process::Command;

const WRANGLER: &str = "wrangler@4.176.0";

/// Looks after app requests in the votes Worker's database. `D1_WHERE=--local`
/// uses the database of `wrangler dev`.
pub fn run(root: &Path, args: &[&str]) -> Result<(), String> {
    let sql = sql(args).ok_or(crate::USAGE)?;
    let place = std::env::var("D1_WHERE")
        .ok()
        .filter(|w| !w.is_empty())
        .unwrap_or_else(|| "--remote".into());
    let status = Command::new("npx")
        .args([
            "-y",
            WRANGLER,
            "d1",
            "execute",
            "rustyard-votes",
            &place,
            "--command",
            &sql,
        ])
        .current_dir(root.join("votes-worker"))
        .status()
        .map_err(|e| format!("npx: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("wrangler failed: {status}"))
    }
}

/// None unless every argument is safe to put in SQL: an id has only digits,
/// and a name no quotes.
fn sql(args: &[&str]) -> Option<String> {
    match args {
        ["pending"] => Some("SELECT r.id, r.name, COUNT(v.device) AS votes FROM requests r LEFT JOIN votes v ON v.request_id = r.id WHERE r.status = 'pending' GROUP BY r.id ORDER BY votes DESC, r.id LIMIT 100".into()),
        ["misses"] => Some("SELECT term, kind, SUM(n) AS searches, COUNT(*) AS days FROM misses GROUP BY term, kind ORDER BY searches DESC, term LIMIT 100".into()),
        ["approve", id] => change(id, "status = 'approved'"),
        ["reject", id] => change(id, "status = 'rejected'"),
        ["building", id] => change(id, "building = 1 - building"),
        ["rename", id, name] => {
            let key = normalize(name);
            (is_name(name) && !key.is_empty())
                .then(|| change(id, &format!("name = '{name}', key = '{key}'")))
                .flatten()
        }
        _ => None,
    }
}

fn change(id: &str, set: &str) -> Option<String> {
    let is_id = (1..=9).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit());
    is_id.then(|| format!("UPDATE requests SET {set} WHERE id = {id} RETURNING id, name, status, building"))
}

fn is_name(name: &str) -> bool {
    (2..=60).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" .+#&-".contains(&b))
}

#[cfg(test)]
mod tests {
    use super::sql;

    #[test]
    fn a_request_is_changed_by_its_id() {
        assert_eq!(
            sql(&["rename", "7", "Notepad++ 2"]).as_deref(),
            Some(
                "UPDATE requests SET name = 'Notepad++ 2', key = 'notepad2' WHERE id = 7 RETURNING id, name, status, building"
            )
        );
    }

    #[test]
    fn nothing_unsafe_reaches_the_sql() {
        for args in [
            &["approve"][..],
            &["approve", ""],
            &["approve", "1 OR 1=1"],
            &["approve", "1234567890"],
            &["rename", "7", "x'; DROP TABLE requests; --"],
            &["rename", "7", "a"],
            &["rename", "7", "++"],
            &["rename", "7", "søk"],
            &["rename", "7", &"a".repeat(61)],
            &["drop"],
        ] {
            assert_eq!(sql(args), None, "{args:?}");
        }
    }
}
