//! Everything the Worker asks of its database. The statements that belong
//! together run as one transaction (a D1 batch), so two calls at the same
//! moment cannot both slip under a limit.

use crate::input::Kind;
use crate::limits::{MISSES_PER_DAY, MOST_PENDING, NEW_PER_DAY, TRIES_PER_DAY, TRIES_PER_REQUEST};
use serde::{Deserialize, Serialize};

#[derive(Clone)]
pub enum Value {
    Text(String),
    Number(u32),
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Self::Text(s.into())
    }
}

impl From<u32> for Value {
    fn from(n: u32) -> Self {
        Self::Number(n)
    }
}

pub struct Statement {
    pub sql: &'static str,
    pub values: Vec<Value>,
}

fn statement<const N: usize>(sql: &'static str, values: [Value; N]) -> Statement {
    Statement {
        sql,
        values: values.into(),
    }
}

/// A public request, as `GET /votes/v1/requests` answers and the site reads.
#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub struct Listed {
    pub id: u32,
    pub name: String,
    pub votes: u32,
    #[serde(deserialize_with = "flag")]
    pub building: bool,
}

/// SQLite has no booleans.
fn flag<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(u8::deserialize(d)? != 0)
}

pub fn listed() -> Statement {
    statement(
        "SELECT r.id, r.name, r.building, COUNT(v.device) AS votes
         FROM requests r LEFT JOIN votes v ON v.request_id = r.id
         WHERE r.status = 'approved'
         GROUP BY r.id ORDER BY votes DESC, r.name",
        [],
    )
}

/// The votes a request has and whether this device's is among them. No row
/// when there is no such request or it was rejected.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Tally {
    pub votes: u32,
    #[serde(deserialize_with = "flag")]
    pub voted: bool,
}

fn tally(request: u32, device: &str) -> Statement {
    statement(
        "SELECT (SELECT COUNT(*) FROM votes WHERE request_id = r.id) AS votes,
                EXISTS (SELECT 1 FROM votes WHERE request_id = r.id AND device = ?2) AS voted
         FROM requests r WHERE r.id = ?1 AND r.status <> 'rejected'",
        [request.into(), device.into()],
    )
}

/// The last statement answers with a [`Tally`]. `voted` is false when a
/// limit was reached.
pub fn vote(day: &str, network: &str, request: u32, device: &str) -> Vec<Statement> {
    vec![
        statement(
            "INSERT INTO network_use (day, network, request_id, tries)
             SELECT ?1, ?2, id, 1 FROM requests WHERE id = ?3 AND status <> 'rejected'
             ON CONFLICT DO UPDATE SET tries = tries + 1",
            [day.into(), network.into(), request.into()],
        ),
        statement(
            "INSERT INTO votes (request_id, device)
             SELECT id, ?4 FROM requests
             WHERE id = ?3 AND status <> 'rejected'
               AND (SELECT tries FROM network_use WHERE day = ?1 AND network = ?2 AND request_id = ?3) <= ?5
               AND (SELECT SUM(tries) FROM network_use WHERE day = ?1 AND network = ?2 AND request_id > 0) <= ?6
             ON CONFLICT DO NOTHING",
            [
                day.into(),
                network.into(),
                request.into(),
                device.into(),
                TRIES_PER_REQUEST.into(),
                TRIES_PER_DAY.into(),
            ],
        ),
        tally(request, device),
    ]
}

/// The last statement answers with a [`Tally`]. Gives no try back.
pub fn take_back(request: u32, device: &str) -> Vec<Statement> {
    vec![
        statement(
            "DELETE FROM votes WHERE request_id = ?1 AND device = ?2",
            [request.into(), device.into()],
        ),
        tally(request, device),
    ]
}

/// What came of asking for a name.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Asked {
    /// The request with that name, new or old. None when a limit was reached.
    pub id: Option<u32>,
    pub status: Option<String>,
    pub pending: u32,
}

impl Asked {
    pub fn full(&self) -> bool {
        self.pending >= MOST_PENDING
    }
}

/// The last statement answers with an [`Asked`]. A name that is already
/// there uses up none of the network's new requests.
pub fn ask(day: &str, network: &str, name: &str, key: &str) -> Vec<Statement> {
    vec![
        statement(
            "INSERT INTO network_use (day, network, request_id, tries)
             SELECT ?1, ?2, 0, 1 WHERE NOT EXISTS (SELECT 1 FROM requests WHERE key = ?3)
             ON CONFLICT DO UPDATE SET tries = tries + 1",
            [day.into(), network.into(), key.into()],
        ),
        // The vote that comes with it must fit too, or the request would
        // start without one.
        statement(
            "INSERT INTO requests (name, key)
             SELECT ?3, ?4
             WHERE (SELECT tries FROM network_use WHERE day = ?1 AND network = ?2 AND request_id = 0) <= ?5
               AND (SELECT COALESCE(SUM(tries), 0) FROM network_use
                    WHERE day = ?1 AND network = ?2 AND request_id > 0) < ?6
               AND (SELECT COUNT(*) FROM requests WHERE status = 'pending') < ?7
             ON CONFLICT DO NOTHING",
            [
                day.into(),
                network.into(),
                name.into(),
                key.into(),
                NEW_PER_DAY.into(),
                TRIES_PER_DAY.into(),
                MOST_PENDING.into(),
            ],
        ),
        statement(
            "SELECT (SELECT id FROM requests WHERE key = ?1) AS id,
                    (SELECT status FROM requests WHERE key = ?1) AS status,
                    (SELECT COUNT(*) FROM requests WHERE status = 'pending') AS pending",
            [key.into()],
        ),
    ]
}

pub fn miss(day: &str, term: &str, kind: Kind) -> Vec<Statement> {
    vec![
        statement(
            "INSERT INTO miss_days (day, terms)
             SELECT ?1, 1 WHERE NOT EXISTS (SELECT 1 FROM misses WHERE day = ?1 AND term = ?2 AND kind = ?3)
             ON CONFLICT DO UPDATE SET terms = terms + 1 WHERE terms <= ?4",
            [day.into(), term.into(), kind.as_str().into(), MISSES_PER_DAY.into()],
        ),
        statement(
            "INSERT INTO misses (day, term, kind, n)
             SELECT ?1, ?2, ?3, 1
             WHERE (SELECT terms FROM miss_days WHERE day = ?1) <= ?4
                OR EXISTS (SELECT 1 FROM misses WHERE day = ?1 AND term = ?2 AND kind = ?3)
             ON CONFLICT DO UPDATE SET n = n + 1",
            [day.into(), term.into(), kind.as_str().into(), MISSES_PER_DAY.into()],
        ),
    ]
}

/// The daily clean-up, for the `today` it runs on.
pub fn clean_up(today: &str) -> Vec<Statement> {
    vec![
        statement("DELETE FROM network_use WHERE day < date(?1, '-1 day')", [today.into()]),
        statement("DELETE FROM misses WHERE day < date(?1, '-12 months')", [today.into()]),
        statement(
            "DELETE FROM misses WHERE day < date(?1, '-30 days')
             AND term IN (SELECT term FROM misses GROUP BY term HAVING SUM(n) < 3)",
            [today.into()],
        ),
        statement("DELETE FROM miss_days WHERE day < ?1", [today.into()]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::types::ToSqlOutput;
    use rusqlite::{Connection, Row, ToSql, params_from_iter};

    const TODAY: &str = "2026-12-22";

    impl ToSql for Value {
        fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
            match self {
                Self::Text(s) => s.to_sql(),
                // D1 takes JavaScript numbers, which SQLite reads as REAL.
                Self::Number(n) => Ok(ToSqlOutput::from(f64::from(*n))),
            }
        }
    }

    struct Db(Connection);

    impl Db {
        fn new() -> Self {
            let db = Connection::open_in_memory().unwrap();
            db.execute_batch(include_str!("../migrations/0001_init.sql")).unwrap();
            Self(db)
        }

        /// Runs a batch and reads the last statement's row.
        fn run<T>(&self, batch: Vec<Statement>, read: impl Fn(&Row) -> rusqlite::Result<T>) -> Option<T> {
            self.0.execute_batch("BEGIN").unwrap();
            let mut last = None;
            for s in batch {
                let mut prepared = self.0.prepare(s.sql).unwrap();
                let mut rows = prepared.query(params_from_iter(&s.values)).unwrap();
                last = None;
                while let Some(row) = rows.next().unwrap() {
                    last = Some(read(row).unwrap());
                }
            }
            self.0.execute_batch("COMMIT").unwrap();
            last
        }

        fn number(&self, sql: &str) -> u32 {
            self.0.query_row(sql, [], |r| r.get(0)).unwrap()
        }

        fn approved(&self, name: &str) -> u32 {
            let sql = "INSERT INTO requests (name, key, status) VALUES (?1, lower(?1), 'approved') RETURNING id";
            self.0.query_row(sql, [name], |r| r.get(0)).unwrap()
        }

        fn vote(&self, network: &str, request: u32, device: &str) -> Option<(u32, bool)> {
            self.run(vote(TODAY, network, request, device), |r| {
                Ok((r.get("votes")?, r.get("voted")?))
            })
        }

        fn take_back(&self, request: u32, device: &str) -> Option<(u32, bool)> {
            self.run(take_back(request, device), |r| Ok((r.get("votes")?, r.get("voted")?)))
        }

        fn ask(&self, network: &str, name: &str) -> Asked {
            let key = rustyard_core::registry::normalize(name);
            self.run(ask(TODAY, network, name, &key), |r| {
                Ok(Asked {
                    id: r.get("id")?,
                    status: r.get("status")?,
                    pending: r.get("pending")?,
                })
            })
            .unwrap()
        }

        fn miss(&self, day: &str, term: &str, kind: Kind) {
            self.run(miss(day, term, kind), |_| Ok(()));
        }
    }

    #[test]
    fn a_device_votes_once_for_a_request() {
        let db = Db::new();
        let blender = db.approved("Blender");
        assert_eq!(db.vote("home", blender, "a"), Some((1, true)));
        assert_eq!(db.vote("home", blender, "a"), Some((1, true)));
        assert_eq!(db.vote("phone", blender, "a"), Some((1, true)));
        assert_eq!(db.vote("home", blender, "b"), Some((2, true)));
    }

    #[test]
    fn a_network_adds_five_votes_to_a_request_in_a_day() {
        let db = Db::new();
        let blender = db.approved("Blender");
        for n in 1..=5 {
            assert_eq!(db.vote("home", blender, &n.to_string()), Some((n, true)));
        }
        assert_eq!(db.vote("home", blender, "6"), Some((5, false)), "limited");
        assert_eq!(db.vote("home", blender, "1"), Some((5, true)), "its vote still stands");
        assert_eq!(db.vote("office", blender, "6"), Some((6, true)));
    }

    #[test]
    fn a_network_tries_forty_times_a_day_over_all_requests() {
        let db = Db::new();
        let requests: Vec<u32> = (0..41).map(|n| db.approved(&format!("App {n}"))).collect();
        for r in &requests[..40] {
            assert_eq!(db.vote("home", *r, "a"), Some((1, true)));
        }
        assert_eq!(db.vote("home", requests[40], "a"), Some((0, false)));
        assert_eq!(db.vote("office", requests[40], "a"), Some((1, true)));
        assert_eq!(db.ask("home", "Another app").id, None, "no request without its vote");
    }

    #[test]
    fn a_vote_taken_back_gives_no_try_back() {
        let db = Db::new();
        let blender = db.approved("Blender");
        for _ in 0..5 {
            assert_eq!(db.vote("home", blender, "a"), Some((1, true)));
            assert_eq!(db.take_back(blender, "a"), Some((0, false)));
        }
        assert_eq!(db.vote("home", blender, "a"), Some((0, false)));
        assert_eq!(db.take_back(blender, "never voted"), Some((0, false)));
    }

    #[test]
    fn a_missing_or_rejected_request_takes_no_votes_and_stores_nothing() {
        let db = Db::new();
        let spam = db.approved("Spam");
        db.0.execute("UPDATE requests SET status = 'rejected'", []).unwrap();
        assert_eq!(db.vote("home", spam, "a"), None);
        assert_eq!(db.vote("home", 999, "a"), None);
        assert_eq!(db.number("SELECT COUNT(*) FROM network_use"), 0);
        assert_eq!(db.number("SELECT COUNT(*) FROM votes"), 0);
    }

    #[test]
    fn spellings_of_one_program_make_one_request() {
        let db = Db::new();
        let first = db.ask("home", "VS Code");
        assert_eq!(first.status.as_deref(), Some("pending"));
        let again = db.ask("home", "vscode");
        assert_eq!(again.id, first.id);
        assert_eq!(again.pending, 1);
        assert_eq!(db.number("SELECT tries FROM network_use WHERE request_id = 0"), 1);
    }

    #[test]
    fn a_network_adds_five_requests_in_a_day() {
        let db = Db::new();
        for n in 1..=5 {
            assert!(db.ask("home", &format!("App {n}")).id.is_some());
        }
        let sixth = db.ask("home", "App 6");
        assert_eq!((sixth.id, sixth.full()), (None, false));
        assert!(db.ask("home", "App 1").id.is_some(), "a name that is there is found");
        assert!(db.ask("office", "App 6").id.is_some());
    }

    #[test]
    fn no_new_names_while_too_many_wait() {
        let db = Db::new();
        let fill = format!(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {MOST_PENDING})
             INSERT INTO requests (name, key) SELECT 'App ' || i, 'app' || i FROM n"
        );
        db.0.execute(&fill, []).unwrap();
        let refused = db.ask("home", "Blender");
        assert_eq!((refused.id, refused.full()), (None, true));
        assert!(db.ask("home", "App 7").id.is_some());
    }

    #[test]
    fn only_approved_requests_are_listed_most_votes_first() {
        let db = Db::new();
        db.ask("home", "Waiting");
        let (blender, audacity, notion) = (db.approved("Blender"), db.approved("Audacity"), db.approved("Notion"));
        db.0.execute("UPDATE requests SET building = 1 WHERE id = ?1", [notion])
            .unwrap();
        db.vote("home", notion, "a");
        db.vote("home", notion, "b");
        db.0.execute(
            "INSERT INTO requests (name, key, status) VALUES ('Spam', 'spam', 'rejected')",
            [],
        )
        .unwrap();
        let s = listed();
        let rows: Vec<Listed> =
            db.0.prepare(s.sql)
                .unwrap()
                .query_map([], |r| {
                    Ok(Listed {
                        id: r.get("id")?,
                        name: r.get("name")?,
                        votes: r.get("votes")?,
                        building: r.get("building")?,
                    })
                })
                .unwrap()
                .map(Result::unwrap)
                .collect();
        let row = |id, name: &str, votes, building| Listed {
            id,
            name: name.into(),
            votes,
            building,
        };
        assert_eq!(
            rows,
            [
                row(notion, "Notion", 2, true),
                row(audacity, "Audacity", 0, false),
                row(blender, "Blender", 0, false)
            ]
        );
    }

    #[test]
    fn failed_searches_are_counted_by_day_and_capped() {
        let db = Db::new();
        db.miss(TODAY, "blender", Kind::None);
        db.miss(TODAY, "blender", Kind::None);
        db.miss(TODAY, "blender", Kind::Weak);
        assert_eq!(
            db.number("SELECT n FROM misses WHERE term = 'blender' AND kind = 'none'"),
            2
        );
        assert_eq!(db.number("SELECT terms FROM miss_days"), 2);
        db.0.execute("UPDATE miss_days SET terms = ?1", [MISSES_PER_DAY])
            .unwrap();
        for _ in 0..3 {
            db.miss(TODAY, "one too many", Kind::None);
        }
        assert_eq!(db.number("SELECT COUNT(*) FROM misses"), 2);
        assert_eq!(db.number("SELECT terms FROM miss_days"), MISSES_PER_DAY + 1);
        db.miss(TODAY, "blender", Kind::None);
        assert_eq!(
            db.number("SELECT n FROM misses WHERE term = 'blender' AND kind = 'none'"),
            3
        );
        db.miss("2026-12-23", "next day", Kind::None);
        assert_eq!(db.number("SELECT COUNT(*) FROM misses"), 3);
    }

    #[test]
    fn old_rows_are_deleted() {
        let db = Db::new();
        for day in ["2026-12-20", "2026-12-21", TODAY] {
            let sql = "INSERT INTO network_use VALUES (?1, 'home', 1, 1)";
            db.0.execute(sql, [day]).unwrap();
        }
        for (day, term, n) in [
            ("2025-12-21", "blender", 9),
            ("2025-12-22", "blender", 9),
            ("2026-11-21", "typo", 2),
            ("2026-11-21", "twice", 2),
            ("2026-12-21", "twice", 1),
            ("2026-11-22", "recent", 1),
        ] {
            let sql = "INSERT INTO misses VALUES (?1, ?2, 'none', ?3)";
            db.0.execute(sql, (day, term, n)).unwrap();
        }
        db.run(clean_up(TODAY), |_| Ok(()));
        assert_eq!(db.number("SELECT COUNT(*) FROM network_use"), 2);
        let mut left =
            db.0.prepare("SELECT term || ' ' || day FROM misses ORDER BY 1")
                .unwrap();
        let left: Vec<String> = left.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(
            left,
            [
                "blender 2025-12-22",
                "recent 2026-11-22",
                "twice 2026-11-21",
                "twice 2026-12-21"
            ]
        );
    }
}
