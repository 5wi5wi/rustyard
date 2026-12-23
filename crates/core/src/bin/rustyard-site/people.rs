//! The team and the contributors, with their pictures.

use crate::pictures::{ICON_SIZE, Picture, local_pictures};
use crate::static_files::FILES;
use crate::text::esc;
use rustyard_core::credits::PEOPLE;
use rustyard_core::crew::{LEVELS, Level, Merged, STAMPS, Stamp, level};
use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::Path;

/// GitHub logins of Rustyard's contributors: the authors of merged pull
/// requests, most first, then anyone else GitHub counts commits for. The Site
/// workflow saves them to the file `RUSTYARD_CONTRIBUTORS` names, one a line.
fn own_contributors() -> String {
    file_named_by("RUSTYARD_CONTRIBUTORS")
}

/// The apps people added to the registry, newest first, as `<app id> <login>`
/// a line. The Site workflow saves them to the file `RUSTYARD_CONTRIBUTED` names.
pub(super) fn own_contributed() -> String {
    file_named_by("RUSTYARD_CONTRIBUTED")
}

fn file_named_by(var: &str) -> String {
    std::env::var_os(var)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default()
}

/// Someone outside the team, not a bot, with a login GitHub could have
/// given, so it is safe in a link.
fn outside_login(login: &str) -> bool {
    !login.is_empty()
        && login.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !login.ends_with("-bot")
        && !PEOPLE.iter().any(|p| p.login.eq_ignore_ascii_case(login))
}

/// The people outside the team to thank, each once.
fn contributors(list: &str) -> Vec<&str> {
    let mut seen = BTreeSet::new();
    list.lines()
        .map(str::trim)
        .filter(|l| outside_login(l) && seen.insert(l.to_ascii_lowercase()))
        .collect()
}

/// The apps people outside the team added, newest first, with who added each.
pub(super) fn contributed(list: &str) -> Vec<(&str, &str)> {
    list.lines()
        .filter_map(|l| l.trim().split_once(' '))
        .map(|(id, login)| (id, login.trim()))
        .filter(|(_, login)| outside_login(login))
        .collect()
}

/// Someone on the team or outside it, with the site's copy of their GitHub
/// picture when it could be fetched.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Contributor {
    pub(super) login: String,
    pub(super) avatar: Option<Picture>,
    pub(super) work: Work,
}

/// What someone's merged pull requests did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Work {
    pub(super) merged: usize,
    pub(super) apps: usize,
    /// Changes to listed apps.
    pub(super) updates: usize,
    /// Bugs fixed in Rustyard itself.
    pub(super) fixes: usize,
    pub(super) improvements: usize,
    /// How many changed Rustyard itself.
    pub(super) on_rustyard: usize,
    pub(super) stamps: Vec<&'static Stamp>,
}

impl Work {
    fn of(login: &str, merged: &[Merged], contributed: &str) -> Work {
        let theirs: Vec<&Merged> = merged.iter().filter(|p| p.login.eq_ignore_ascii_case(login)).collect();
        Work {
            merged: theirs.len(),
            apps: contributed
                .lines()
                .filter_map(|l| l.trim().split_once(' '))
                .filter(|(_, by)| by.trim().eq_ignore_ascii_case(login))
                .count(),
            updates: theirs.iter().filter(|p| p.updates_a_listing()).count(),
            fixes: theirs
                .iter()
                .filter(|p| p.changes_rustyard() && p.has_label("bug"))
                .count(),
            improvements: theirs
                .iter()
                .filter(|p| p.changes_rustyard() && !p.has_label("bug"))
                .count(),
            on_rustyard: theirs.iter().filter(|p| p.changes_rustyard()).count(),
            stamps: STAMPS
                .iter()
                .filter(|stamp| theirs.iter().any(|p| stamp.is_on(p)))
                .collect(),
        }
    }

    pub(super) fn level(&self) -> &'static Level {
        level(self.merged).0
    }

    pub(super) fn stamp_icons(&self) -> String {
        self.stamps.iter().map(|s| s.icon).collect()
    }

    /// "2 apps, 1 fix".
    pub(super) fn summary(&self) -> String {
        [
            (self.apps, "app", "apps"),
            (self.updates, "update", "updates"),
            (self.fixes, "fix", "fixes"),
            (self.improvements, "improvement", "improvements"),
        ]
        .into_iter()
        .filter(|(n, _, _)| *n > 0)
        .map(|(n, one, many)| format!("{n} {}", if n == 1 { one } else { many }))
        .collect::<Vec<_>>()
        .join(", ")
    }
}

/// The people the About page shows: the team, and the contributors to thank.
#[derive(Debug, Default)]
pub(super) struct Faces {
    pub(super) team: Vec<Contributor>,
    pub(super) thanks: Vec<Contributor>,
}

/// The team and the people to thank, with the site's own copies of their
/// GitHub pictures, so visitors never load one from GitHub.
pub(super) fn local_faces(out: &Path) -> Faces {
    let list = own_contributors();
    let team: Vec<&str> = PEOPLE.iter().map(|p| p.login).collect();
    let thanks = contributors(&list);
    let urls: Vec<String> = team.iter().chain(&thanks).map(|l| avatar_url(l)).collect();
    let avatars = local_pictures(&urls, out, "avatars");
    println!("fetched {} of {} pictures of people", avatars.len(), urls.len());
    let merged: Vec<Merged> = file_named_by("RUSTYARD_MERGED")
        .lines()
        .filter_map(Merged::parse)
        .collect();
    let contributed = own_contributed();
    let with_pictures = |logins: Vec<&str>| {
        logins
            .into_iter()
            .map(|login| Contributor {
                login: login.to_string(),
                avatar: avatars.get(&avatar_url(login)).cloned(),
                work: Work::of(login, &merged, &contributed),
            })
            .collect()
    };
    Faces {
        team: with_pictures(team),
        thanks: with_pictures(thanks),
    }
}

fn avatar_url(login: &str) -> String {
    format!("https://avatars.githubusercontent.com/{login}?size={ICON_SIZE}")
}

/// A contributor's picture, or the first letter of their login.
pub(super) fn avatar(c: &Contributor) -> String {
    match &c.avatar {
        Some(p) => format!(
            r#"<img class="avatar" src="{}" width="40" height="40" alt="" loading="lazy">"#,
            esc(&p.path)
        ),
        None => format!(
            r#"<span class="avatar" aria-hidden="true">{}</span>"#,
            initial(&c.login)
        ),
    }
}

fn initial(login: &str) -> String {
    login.chars().take(1).flat_map(char::to_uppercase).collect()
}

const THANKS_W: usize = 720;
const THANKS_COLUMNS: usize = 8;
const THANKS_CELL_H: usize = 132;
const THANKS_PICTURE: usize = 56;
/// Longer logins are cut short to fit under their picture.
const THANKS_LOGIN_CHARS: usize = 13;
/// Half the size of the badge people put on their profiles.
const LEVEL_BADGE: (usize, usize) = (162, 45);
const LEVEL_H: usize = 61;
const MVP_HEADING_H: usize = 32;
const CROWN: &[u8] = include_bytes!("../../../../../site/art/crown.svg");

struct Colours {
    text: &'static str,
    quiet: &'static str,
    edge: &'static str,
}

/// The contributors as pictures with their logins, light and dark, for the
/// README. GitHub shows a README's SVG as an image, which loads nothing from
/// elsewhere, so the pictures are inside it.
pub(super) fn contributor_files(thanks: &[Contributor]) -> Vec<(&'static str, String)> {
    if thanks.is_empty() {
        return Vec::new();
    }
    [
        (
            "contributors-light.svg",
            Colours {
                text: "#4a4945",
                quiet: "#6b6962",
                edge: "#e8e6dc",
            },
        ),
        (
            "contributors-dark.svg",
            Colours {
                text: "#d6d2ca",
                quiet: "#a19c92",
                edge: "#3b3934",
            },
        ),
    ]
    .into_iter()
    .map(|(file, colours)| (file, contributor_svg(thanks, &colours)))
    .collect()
}

/// As many as fit on one row.
const MVPS: usize = 5;

/// The contributors in the order they are shown.
pub(super) struct Crew<'a> {
    /// The [`MVPS`] with the most changes to Rustyard itself, most first.
    pub(super) mvps: Vec<&'a Contributor>,
    /// Everyone else by level, highest first. Levels nobody has are left out.
    /// Someone with only commits is on the lowest.
    pub(super) levels: Vec<(&'static Level, Vec<&'a Contributor>)>,
}

pub(super) fn crew(thanks: &[Contributor]) -> Crew<'_> {
    let (mut mvps, mut rest): (Vec<_>, Vec<_>) = thanks.iter().partition(|c| c.work.on_rustyard > 0);
    mvps.sort_by_key(|c| std::cmp::Reverse((c.work.on_rustyard, c.work.merged)));
    rest.extend(mvps.split_off(mvps.len().min(MVPS)));
    let levels = LEVELS
        .iter()
        .rev()
        .map(|l| {
            let people = rest.iter().copied().filter(|c| c.work.level() == l).collect();
            (l, people)
        })
        .filter(|(_, people): &(_, Vec<_>)| !people.is_empty())
        .collect();
    Crew { mvps, levels }
}

pub(super) fn badge_file(level: &Level) -> String {
    format!("crew/{}.svg", level.slug)
}

fn contributor_svg(thanks: &[Contributor], colours: &Colours) -> String {
    let crew = crew(thanks);
    let mut body = String::new();
    let mut top = 0;
    if !crew.mvps.is_empty() {
        let _ = write!(
            body,
            r#"{}<text class="h" x="355" y="21">MVPs</text>"#,
            embedded(CROWN, 312, 2, (33, 24))
        );
        top += MVP_HEADING_H;
        top += grid(&mut body, &crew.mvps, top, colours);
    }
    for (level, people) in &crew.levels {
        let file = badge_file(level);
        let (_, badge) = FILES
            .iter()
            .find(|(name, _)| *name == file)
            .expect("every level has a badge");
        body.push_str(&embedded(badge, (THANKS_W - LEVEL_BADGE.0) / 2, top + 8, LEVEL_BADGE));
        top += LEVEL_H;
        top += grid(&mut body, people, top, colours);
    }

    let logins: Vec<&str> = thanks.iter().map(|c| c.login.as_str()).collect();
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{THANKS_W}" height="{top}" viewBox="0 0 {THANKS_W} {top}" role="img" aria-label="Rustyard's contributors: {}"><style>.t{{font:12px -apple-system,"Segoe UI",Helvetica,Arial,sans-serif;fill:{}}}.q{{font-size:11px;fill:{}}}.h{{font:600 20px -apple-system,"Segoe UI",Helvetica,Arial,sans-serif;fill:{}}}.l{{font-size:22px;font-weight:600}}</style><defs><clipPath id="round" clipPathUnits="objectBoundingBox"><circle cx=".5" cy=".5" r=".5"/></clipPath></defs>{body}</svg>
"#,
        esc(&logins.join(", ")),
        colours.text,
        colours.quiet,
        colours.text,
    )
}

fn embedded(svg: &[u8], x: usize, y: usize, (w, h): (usize, usize)) -> String {
    use base64::Engine as _;
    format!(
        r#"<image href="data:image/svg+xml;base64,{}" x="{x}" y="{y}" width="{w}" height="{h}"/>"#,
        base64::engine::general_purpose::STANDARD.encode(svg)
    )
}

/// Pictures with logins and work under them. Returns the height it took.
fn grid(body: &mut String, people: &[&Contributor], top: usize, colours: &Colours) -> usize {
    let cell_w = THANKS_W / THANKS_COLUMNS;
    for (row, people) in people.chunks(THANKS_COLUMNS).enumerate() {
        let left = (THANKS_W - people.len() * cell_w) / 2;
        let top = top + row * THANKS_CELL_H + 8;
        for (i, c) in people.iter().enumerate() {
            let cx = left + i * cell_w + cell_w / 2;
            face(body, c, cx, top, colours);
            let _ = write!(
                body,
                r#"<text class="t" x="{cx}" y="{}" text-anchor="middle">{}</text><text class="t q" x="{cx}" y="{}" text-anchor="middle">{}</text><text class="t" x="{cx}" y="{}" text-anchor="middle">{}</text>"#,
                top + THANKS_PICTURE + 20,
                esc(&shortened(&c.login, THANKS_LOGIN_CHARS)),
                top + THANKS_PICTURE + 35,
                c.work.summary(),
                top + THANKS_PICTURE + 53,
                c.work.stamp_icons()
            );
        }
    }
    people.len().div_ceil(THANKS_COLUMNS) * THANKS_CELL_H
}

fn face(body: &mut String, c: &Contributor, cx: usize, top: usize, colours: &Colours) {
    use base64::Engine as _;
    let r = THANKS_PICTURE / 2;
    let edge = colours.edge;
    let _ = match &c.avatar {
        Some(p) => write!(
            body,
            r#"<image href="data:image/png;base64,{}" x="{}" y="{top}" width="{THANKS_PICTURE}" height="{THANKS_PICTURE}" clip-path="url(#round)"/>"#,
            base64::engine::general_purpose::STANDARD.encode(&p.png),
            cx - r
        ),
        None => write!(
            body,
            r#"<circle cx="{cx}" cy="{}" r="{r}" fill="{edge}"/><text class="t l" x="{cx}" y="{}" text-anchor="middle">{}</text>"#,
            top + r,
            top + r + 8,
            esc(&initial(&c.login))
        ),
    };
    let _ = write!(
        body,
        r#"<circle cx="{cx}" cy="{}" r="{r}" fill="none" stroke="{edge}"/>"#,
        top + r
    );
}

fn shortened(text: &str, chars: usize) -> String {
    if text.chars().count() <= chars {
        return text.to_string();
    }
    let mut short: String = text.chars().take(chars - 1).collect();
    short.push('…');
    short
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{crew_members, thanks};

    #[test]
    fn contributors_leave_out_the_team_and_bots() {
        let list = "byggmesterPRO\nMSKRE\nsemantic-release-bot\ndependabot[bot]\nDamienDrash\n\nerkamyaman\n<script>\ndamiendrash\n";
        assert_eq!(contributors(list), ["DamienDrash", "erkamyaman"]);
    }

    #[test]
    fn contributor_files_carry_their_pictures_in_both_themes() {
        assert!(contributor_files(&[]).is_empty());
        let files = contributor_files(&thanks());
        let names: Vec<_> = files.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["contributors-light.svg", "contributors-dark.svg"]);
        for (_, svg) in &files {
            assert!(svg.starts_with(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="720" height="193" viewBox="0 0 720 193" role="img" aria-label="Rustyard's contributors: Squirreljetpack, erkamyaman">"#
            ));
            assert!(svg.contains(r#"href="data:image/png;base64,AQID""#));
            assert!(svg.contains(">Squirreljetp…</text>"));
            assert!(svg.contains(r#"text-anchor="middle">E</text>"#));
            assert!(!svg.replace("http://www.w3.org/2000/svg", "").contains("http"));
        }
        let nine = vec![thanks()[1].clone(); 9];
        assert!(contributor_files(&nine)[0].1.contains(r#"height="325""#));
    }

    #[test]
    fn contributed_apps_leave_out_the_team_and_bots() {
        let list = "cyst Squirreljetpack\nzed mskre\nfoo dependabot[bot]\nbar renovate-bot\n\nraddle ppmpreetham\n";
        assert_eq!(
            contributed(list),
            [("cyst", "Squirreljetpack"), ("raddle", "ppmpreetham")]
        );
    }

    #[test]
    fn work_counts_a_listing_change_as_an_update_and_not_a_fix() {
        let merged: Vec<Merged> = [
            "1\tAnn\tUser\t2026-12-20T00:00:01Z\tnew app\tAdd a and b",
            "2\tann\tUser\t2026-12-20T00:00:02Z\tbug,registry\tfix(registry): use the icon",
            "3\tann\tUser\t2026-12-20T00:00:03Z\tbug\tfix: compare versions",
            "4\tbob\tUser\t2026-12-20T00:00:04Z\tbug\tfix: stop",
        ]
        .iter()
        .filter_map(|l| Merged::parse(l))
        .collect();
        let work = Work::of("ann", &merged, "a ann\nb Ann\nc bob\n");
        assert_eq!((work.merged, work.summary().as_str()), (3, "2 apps, 1 update, 1 fix"));
        assert_eq!(work.on_rustyard, 1);
        assert_eq!(work.stamp_icons(), "📦📋🔧");
        assert_eq!(Work::of("eve", &merged, "").summary(), "");
    }

    #[test]
    fn the_readme_shows_mvps_first_and_then_the_highest_level() {
        let people = crew_members();
        let svg = &contributor_files(&people)[0].1;
        let at = |text: &str| svg.find(text).unwrap_or_else(|| panic!("no {text}"));
        assert!(at(">MVPs<") < at(">fixer<"));
        assert!(at(">fixer<") < at(">three<"));
        assert!(at(">three<") < at(">one<"));
        assert_eq!(svg.matches("data:image/svg+xml").count(), 3);
        assert_eq!(svg.matches(">📦<").count(), 3);
    }

    #[test]
    fn the_five_with_the_most_changes_to_rustyard_are_mvps() {
        let people: Vec<Contributor> = [("a", 1), ("b", 4), ("c", 2), ("d", 3), ("e", 6), ("f", 5)]
            .into_iter()
            .map(|(login, n)| Contributor {
                login: login.into(),
                work: Work {
                    merged: n,
                    on_rustyard: n,
                    ..Work::default()
                },
                ..Contributor::default()
            })
            .collect();
        let crew = crew(&people);
        let logins = |people: &[&Contributor]| people.iter().map(|c| c.login.clone()).collect::<String>();
        assert_eq!(logins(&crew.mvps), "efbdc");
        assert_eq!(crew.levels.len(), 1);
        assert_eq!(logins(&crew.levels[0].1), "a");
    }

    #[test]
    fn someone_with_only_commits_is_on_the_lowest_level() {
        let people = thanks();
        let crew = crew(&people);
        assert_eq!(crew.levels.len(), 1);
        assert_eq!(crew.levels[0].0.name, "Deckhand");
        assert_eq!(crew.levels[0].1.len(), people.len());
    }

    #[test]
    fn the_readme_has_a_key_to_every_stamp() {
        let readme = include_str!("../../../../../README.md");
        for stamp in &STAMPS {
            assert!(
                readme.contains(&format!("{} {}", stamp.icon, stamp.name)),
                "README.md lacks {}",
                stamp.name
            );
        }
    }
}
