use rustyard_core::manifest::Relation;
use rustyard_core::replace::Mode as NameMode;

pub(super) type Names = (Vec<String>, NameMode);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    Redirect,
    Alongside,
    Retire,
}

impl Choice {
    pub(super) fn mode(self) -> Option<NameMode> {
        match self {
            Choice::Redirect => Some(NameMode::Redirect),
            Choice::Retire => Some(NameMode::Retire),
            Choice::Alongside => None,
        }
    }

    pub(super) fn takes_over(self) -> bool {
        self != Choice::Alongside
    }
}

pub(super) fn recommend(rel: Relation, noted: bool) -> Choice {
    if rel == Relation::Direct && !noted {
        Choice::Redirect
    } else {
        Choice::Alongside
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Row {
    pub id: String,
    pub name: String,
    pub names: Vec<String>,
    pub recommended: Choice,
    pub choice: Choice,
    pub note: Option<String>,
    pub alongside: bool,
}

impl Row {
    pub(super) fn new(
        id: &str,
        name: &str,
        names: Vec<String>,
        rel: Relation,
        note: Option<String>,
        installed: bool,
    ) -> Row {
        let recommended = recommend(rel, note.is_some());
        let partial = rel == Relation::Partial;
        Row {
            id: id.to_string(),
            name: name.to_string(),
            names,
            recommended,
            choice: if installed { Choice::Redirect } else { recommended },
            note: note.or_else(|| partial.then(|| "It covers only part of what the old program does.".into())),
            alongside: !installed,
        }
    }

    pub(super) fn fixed(id: &str, name: &str) -> Row {
        Row {
            id: id.to_string(),
            name: name.to_string(),
            names: Vec::new(),
            recommended: Choice::Alongside,
            choice: Choice::Alongside,
            note: None,
            alongside: true,
        }
    }

    pub(super) fn open(&self) -> bool {
        !self.names.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Choices {
    pub rows: Vec<Row>,
    order: Vec<usize>,
}

impl Choices {
    pub(super) fn new(rows: Vec<Row>) -> Choices {
        let mut c = Choices {
            order: (0..rows.len()).collect(),
            rows,
        };
        for i in 0..c.rows.len() {
            if c.rows[i].choice.takes_over() && c.taken(i).is_empty() && c.rows[i].alongside {
                c.rows[i].choice = Choice::Alongside;
            }
        }
        c
    }

    pub(super) fn owner(&self, name: &str) -> Option<usize> {
        self.order
            .iter()
            .copied()
            .find(|&i| self.rows[i].choice.takes_over() && self.rows[i].names.iter().any(|n| n == name))
    }

    pub(super) fn taken(&self, i: usize) -> Vec<String> {
        let row = &self.rows[i];
        if !row.choice.takes_over() {
            return Vec::new();
        }
        row.names.iter().filter(|n| self.owner(n) == Some(i)).cloned().collect()
    }

    pub(super) fn held(&self, i: usize) -> Vec<(String, String)> {
        self.rows[i]
            .names
            .iter()
            .filter_map(|n| {
                let o = self.owner(n).filter(|&o| o != i)?;
                Some((n.clone(), self.rows[o].name.clone()))
            })
            .collect()
    }

    pub(super) fn set(&mut self, i: usize, choice: Choice) {
        let Some(row) = self.rows.get_mut(i) else { return };
        if !row.open() || (choice == Choice::Alongside && !row.alongside) {
            return;
        }
        row.choice = choice;
        if choice.takes_over() {
            self.order.retain(|&j| j != i);
            self.order.insert(0, i);
            for j in 0..self.rows.len() {
                if j != i && self.rows[j].choice.takes_over() && self.taken(j).is_empty() {
                    self.rows[j].choice = if self.rows[j].alongside {
                        Choice::Alongside
                    } else {
                        self.rows[j].choice
                    };
                }
            }
        }
    }

    pub(super) fn all_alongside(&self) -> bool {
        self.rows.iter().all(|r| !r.choice.takes_over())
    }

    pub(super) fn takeovers(&self) -> Vec<(String, Vec<String>, NameMode)> {
        (0..self.rows.len())
            .filter_map(|i| {
                let mode = self.rows[i].choice.mode()?;
                let names = self.taken(i);
                (!names.is_empty()).then(|| (self.rows[i].id.clone(), names, mode))
            })
            .collect()
    }
}

pub(super) fn one_owner(apps: impl IntoIterator<Item = (String, Vec<String>)>) -> Vec<String> {
    let mut claimed: Vec<String> = Vec::new();
    let mut kept = Vec::new();
    for (id, names) in apps {
        let free: Vec<String> = names.into_iter().filter(|n| !claimed.contains(n)).collect();
        if !free.is_empty() {
            claimed.extend(free);
            kept.push(id);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }

    fn direct(id: &str, n: &[&str]) -> Row {
        Row::new(id, id, names(n), Relation::Direct, None, false)
    }

    #[test]
    fn recommends_redirect_only_for_a_plain_direct_replacement() {
        assert_eq!(recommend(Relation::Direct, false), Choice::Redirect);
        assert_eq!(
            recommend(Relation::Direct, true),
            Choice::Alongside,
            "uv: under `uv pip`"
        );
        assert_eq!(recommend(Relation::Partial, false), Choice::Alongside);
        assert_eq!(recommend(Relation::Partial, true), Choice::Alongside);
        for rel in [Relation::Direct, Relation::Partial] {
            for noted in [false, true] {
                assert_ne!(recommend(rel, noted), Choice::Retire);
            }
        }
    }

    #[test]
    fn a_partial_alternative_says_why_and_defaults_alongside() {
        let r = Row::new("jj", "Jujutsu", names(&["git"]), Relation::Partial, None, false);
        assert_eq!(r.choice, Choice::Alongside);
        assert!(r.note.is_some());
        let uv = Row::new(
            "uv",
            "uv",
            names(&["pip"]),
            Relation::Direct,
            Some("under uv pip".into()),
            false,
        );
        assert_eq!(uv.choice, Choice::Alongside);
    }

    #[test]
    fn an_installed_app_cannot_go_alongside() {
        let mut c = Choices::new(vec![Row::new(
            "jj",
            "Jujutsu",
            names(&["git"]),
            Relation::Partial,
            None,
            true,
        )]);
        assert_eq!(c.rows[0].choice, Choice::Redirect);
        c.set(0, Choice::Alongside);
        assert_eq!(c.rows[0].choice, Choice::Redirect);
        c.set(0, Choice::Retire);
        assert_eq!(c.rows[0].choice, Choice::Retire);
    }

    #[test]
    fn the_first_app_keeps_an_old_name() {
        let c = Choices::new(vec![
            direct("eza", &["ls"]),
            direct("lsd", &["ls"]),
            direct("bat", &["cat"]),
        ]);
        assert_eq!(c.rows[0].choice, Choice::Redirect);
        assert_eq!(c.rows[1].choice, Choice::Alongside);
        assert_eq!(c.rows[2].choice, Choice::Redirect);
        assert_eq!(c.owner("ls"), Some(0));
        assert_eq!(c.held(1), vec![("ls".to_string(), "eza".to_string())]);
        assert_eq!(
            c.takeovers(),
            vec![
                ("eza".into(), names(&["ls"]), NameMode::Redirect),
                ("bat".into(), names(&["cat"]), NameMode::Redirect)
            ]
        );
    }

    #[test]
    fn a_name_is_never_taken_twice_whatever_the_user_picks() {
        let mut c = Choices::new(vec![direct("eza", &["ls"]), direct("lsd", &["ls"])]);
        c.set(1, Choice::Redirect);
        assert_eq!(c.rows[1].choice, Choice::Redirect, "the latest pick wins");
        assert_eq!(c.rows[0].choice, Choice::Alongside, "the other one steps aside");
        assert_eq!(c.owner("ls"), Some(1));
        c.set(0, Choice::Retire);
        assert_eq!(c.rows[1].choice, Choice::Alongside);
        let t = c.takeovers();
        assert_eq!(t, vec![("eza".into(), names(&["ls"]), NameMode::Retire)]);
    }

    #[test]
    fn an_app_that_loses_some_names_keeps_the_rest() {
        let c = Choices::new(vec![direct("a", &["grep"]), direct("rg", &["grep", "ag"])]);
        assert_eq!(c.rows[1].choice, Choice::Redirect);
        assert_eq!(c.taken(1), names(&["ag"]));
        assert_eq!(c.held(1), vec![("grep".to_string(), "a".to_string())]);
    }

    #[test]
    fn a_name_left_alone_does_not_block_another_app() {
        let rows = vec![
            Row::new("x", "x", names(&["ls"]), Relation::Partial, None, false),
            direct("lsd", &["ls"]),
        ];
        let c = Choices::new(rows);
        assert_eq!(c.rows[0].choice, Choice::Alongside);
        assert_eq!(c.rows[1].choice, Choice::Redirect);
        assert_eq!(c.owner("ls"), Some(1));
    }

    #[test]
    fn modes_are_carried_per_app() {
        let mut c = Choices::new(vec![
            direct("eza", &["ls"]),
            direct("bat", &["cat"]),
            direct("rg", &["grep"]),
            Row::fixed("zed", "Zed"),
        ]);
        c.set(1, Choice::Retire);
        c.set(2, Choice::Alongside);
        c.set(3, Choice::Redirect);
        assert_eq!(c.rows[3].choice, Choice::Alongside);
        assert_eq!(
            c.takeovers(),
            vec![
                ("eza".into(), names(&["ls"]), NameMode::Redirect),
                ("bat".into(), names(&["cat"]), NameMode::Retire),
            ]
        );
        assert!(!c.all_alongside());
        c.set(0, Choice::Alongside);
        c.set(1, Choice::Alongside);
        assert!(c.all_alongside());
        assert!(c.takeovers().is_empty());
    }

    #[test]
    fn replace_all_takes_each_name_once() {
        let kept = one_owner([
            ("eza".to_string(), names(&["ls"])),
            ("lsd".to_string(), names(&["ls"])),
            ("bat".to_string(), names(&["cat"])),
            ("rg".to_string(), names(&["grep", "ls"])),
        ]);
        assert_eq!(kept, names(&["eza", "bat", "rg"]));
    }
}
