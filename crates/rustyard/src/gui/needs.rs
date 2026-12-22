//! Feature filters on search results and category pages: a Features menu
//! to tick the features apps must have, as `rustyard search --need` does,
//! and what is said about apps no claim speaks of.

use super::*;
use iced::widget::{Column, Row, checkbox, column};
use rustyard_core::api::{self, Coverage};
use rustyard_core::features::{Feature, state_of};
use rustyard_core::wording;

/// Apps no claim speaks of for a feature asked for: left out of the list,
/// or listed after the others when asked to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Unknown {
    pub left_out: usize,
    pub listed: usize,
}

/// `note`, at most `room` characters long when it can be: the `names` in it
/// are cut, never the words around them that say how much is known.
fn cut_names(note: &str, names: &str, room: usize) -> String {
    if note.chars().count() <= room {
        return note.to_string();
    }
    match note.split_once(names) {
        Some((before, after)) => {
            let keep = room
                .saturating_sub(before.chars().count() + after.chars().count())
                .max(4);
            format!("{before}{}{after}", apps::clip(names, keep))
        }
        None => note.to_string(),
    }
}

/// The label of the button under the unknown line, and whether it lists
/// the apps no claim speaks of or hides them.
fn unknown_button(unknown: Unknown) -> (&'static str, bool) {
    match unknown.left_out {
        0 => (wording::hide_unknown(unknown.listed), false),
        n => (wording::show_unknown(n), true),
    }
}

impl Rustyard {
    /// The category of the list on screen: a category's page narrows to it,
    /// search results do not.
    pub(super) fn list_category(&self) -> Option<&str> {
        match self.query.trim().is_empty() {
            true => self.category.as_deref(),
            false => None,
        }
    }

    /// The features some app the words `text` find in `category`, or any
    /// app, is known to have, with how many are, the most known first.
    fn offered(&self, text: &str, category: Option<&str>) -> Vec<(String, usize)> {
        let text = text.trim();
        let mut offered = self.offered.borrow_mut();
        let fresh = offered.as_ref().is_some_and(|o| {
            o.text == text
                && o.category.as_deref() == category
                && std::ptr::eq(o.index.as_ptr(), Arc::as_ptr(&self.index))
        });
        if !fresh {
            *offered = Some(Offered {
                text: text.to_string(),
                category: category.map(str::to_string),
                index: Arc::downgrade(&self.index),
                features: api::offered_for_search(&self.index, text, category, Some(self.host.platform.os))
                    .into_iter()
                    .map(|f| (f.id, f.apps))
                    .collect(),
            });
        }
        offered.as_ref().map(|o| o.features.clone()).unwrap_or_default()
    }

    /// The features in the Features menu for the list on screen: on a
    /// category's page those some app in it is known to have, in search
    /// results those some app the words find is known to have, with how
    /// many are, the most known first. Those picked that no app here has
    /// come first, with no count, so they can still be taken off.
    pub(super) fn menu_features(&self) -> Vec<(&Feature, Option<usize>)> {
        let offered = self.offered(&self.query, self.list_category());
        let picked = self
            .need
            .iter()
            .filter(|id| !offered.iter().any(|(o, _)| o == *id))
            .map(|id| (id.as_str(), None));
        picked
            .chain(offered.iter().map(|(id, n)| (id.as_str(), Some(*n))))
            .filter_map(|(id, n)| Some((self.index.feature(id)?, n)))
            .collect()
    }

    /// Whether the feature `id` can be picked: it is picked already, or
    /// fewer than [`search::MOST_FEATURES`] are.
    pub(super) fn can_press(&self, id: &str) -> bool {
        self.need.iter().any(|n| n == id) || self.need.len() < search::MOST_FEATURES
    }

    /// Requires `id` in the list on screen, or stops requiring it.
    pub(super) fn toggle_need(&mut self, id: String) {
        match self.need.iter().position(|n| *n == id) {
            Some(at) => {
                self.need.remove(at);
            }
            None if self.can_press(&id) => self.need.push(id),
            None => {}
        }
        if self.need.is_empty() {
            self.include_unknown = false;
        }
        self.shown = PAGE;
    }

    pub(super) fn clear_needs(&mut self) {
        self.need.clear();
        self.include_unknown = false;
        self.features_open = false;
        self.feature_find.clear();
    }

    /// Keeps the features asked for that some app in `category`, or any
    /// app, is still known to have.
    pub(super) fn keep_needs_for(&mut self, category: Option<&str>) {
        let offered = self.offered("", category);
        self.need.retain(|id| offered.iter().any(|(o, _)| o == id));
        if self.need.is_empty() {
            self.include_unknown = false;
        }
    }

    /// A search of the index as the list on screen asks for it: `text` in
    /// `category`, with the features pressed, ranked for this computer.
    pub(super) fn list_query(&self, text: &str, category: Option<&str>, desktop_only: bool) -> search::Query {
        search::Query {
            text: text.to_string(),
            os: Some(self.host.platform.os),
            filter: search::Filter {
                gui: desktop_only.then_some(true),
                ..search::Filter::default()
            },
            category: category.map(str::to_string),
            need: self.need.clone(),
            include_unknown: self.include_unknown,
            ..search::Query::default()
        }
    }

    pub(super) fn unknowns(&self, found: &search::Found) -> Unknown {
        let os = Some(self.host.platform.os);
        Unknown {
            left_out: found.unknown_left_out,
            listed: found
                .hits
                .iter()
                .filter(|h| self.need.iter().any(|f| state_of(h.app, f, os).is_none()))
                .count(),
        }
    }

    /// What is known of the features pressed for `app`. `None` when none is
    /// pressed.
    fn coverage(&self, app: &App) -> Option<Coverage> {
        let needed: Vec<&Feature> = self.need.iter().filter_map(|id| self.index.feature(id)).collect();
        (!needed.is_empty()).then(|| api::coverage(app, &needed, Some(self.host.platform.os)))
    }

    /// What is known of the features pressed for `app`, in the words of
    /// `rustyard search`: "Split panes partly, Vim keybindings unknown".
    /// `None` when it is known to have them all, or none is pressed.
    pub(super) fn coverage_note(&self, app: &App) -> Option<String> {
        let note = wording::coverage_note(&self.index, &self.coverage(app)?, false);
        (!note.is_empty()).then_some(note)
    }

    /// The parts of [`Self::coverage_note`], one for each way of having,
    /// each cut to about `room` characters, with the whole part: the names
    /// are cut, never "partly" or "unknown".
    pub(super) fn coverage_parts(&self, app: &App, room: usize) -> Vec<(String, String)> {
        let Some(c) = self.coverage(app) else {
            return Vec::new();
        };
        let only = |ids: &[String], put: fn(&mut Coverage) -> &mut Vec<String>| {
            let mut part = Coverage::default();
            *put(&mut part) = ids.to_vec();
            part
        };
        [
            only(&c.partly, |c| &mut c.partly),
            only(&c.lacks, |c| &mut c.lacks),
            only(&c.planned, |c| &mut c.planned),
            only(&c.unknown, |c| &mut c.unknown),
        ]
        .into_iter()
        .map(|part| {
            let ids = [&part.partly, &part.lacks, &part.planned, &part.unknown]
                .into_iter()
                .flatten()
                .map(|id| self.index.feature_name(id));
            (
                wording::coverage_note(&self.index, &part, false),
                wording::and_list(ids),
            )
        })
        .filter(|(note, _)| !note.is_empty())
        .map(|(note, names)| (cut_names(&note, &names, room), note))
        .collect()
    }

    /// The line under a list about apps no claim speaks of, in the words of
    /// `rustyard search`. `known` is how many apps the list has besides.
    pub(super) fn unknown_line(&self, known: usize, unknown: Unknown) -> Option<String> {
        match unknown.left_out {
            0 => wording::unknown_line(&self.index, &self.need, unknown.listed, known, true),
            n => wording::unknown_line(&self.index, &self.need, n, known, false),
        }
    }

    /// The unknown line with a button to list those apps too, or to hide
    /// them again.
    pub(super) fn unknown_note(&self, known: usize, unknown: Unknown) -> Option<Element<'_, Message>> {
        let line = self.unknown_line(known, unknown)?;
        let (label, show) = unknown_button(unknown);
        Some(
            row![
                muted(line).size(13.5).width(FILL),
                button(text(label).size(13))
                    .padding([6, 14])
                    .style(style::secondary)
                    .on_press(Message::IncludeUnknown(show)),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into(),
        )
    }

    /// What a list that needs features says when it lists nothing, in the
    /// words of `rustyard search`. Search results say so when the words
    /// alone find nothing, and a category's page when "Desktop apps only"
    /// is what leaves nothing.
    pub(super) fn nothing_listed(&self) -> String {
        if !self.query.trim().is_empty() {
            return match self.words_find() {
                true => wording::nothing_known(&self.index, &self.need, true),
                false => apps::nothing_found(&self.query),
            };
        }
        let narrowed = self.category.is_some() || self.desktop_only;
        let none = wording::nothing_known(&self.index, &self.need, narrowed);
        let q = self.list_query("", self.category.as_deref(), false);
        match self.desktop_only && !search::find(&self.index, &q).hits.is_empty() {
            true => format!("{none} Turn off “Desktop apps only” to see the rest."),
            false => none,
        }
    }

    /// The Features menu's button, a button for each feature picked that
    /// takes it off, and the menu itself while it is open. `None` when no
    /// app here is known to have any feature.
    pub(super) fn feature_filters(&self) -> Option<Element<'_, Message>> {
        let features = self.menu_features();
        if features.is_empty() {
            return None;
        }
        let mut label = row![text("Features").size(13)].spacing(8).align_y(Alignment::Center);
        if !self.need.is_empty() {
            label = label.push(
                container(text(self.need.len().to_string()).size(11).font(style::SEMIBOLD))
                    .padding([1, 6])
                    .style(style::count),
            );
        }
        let toggle = button(
            label
                .push(container(pixels::glyph(pixels::CHEVRON_DOWN, 1.0)))
                .height(FILL),
        )
        .height(30)
        .padding([0, 12])
        .style(style::filter(false))
        .on_press(Message::ToggleFeatures);
        let mut bar = Row::new().spacing(8).align_y(Alignment::Center).push(toggle);
        for f in self.need.iter().filter_map(|id| self.index.feature(id)) {
            bar = bar.push(
                button(
                    row![text(f.name.as_str()).size(13), text("×").size(14)]
                        .spacing(6)
                        .height(FILL)
                        .align_y(Alignment::Center),
                )
                .height(30)
                .padding([0, 10])
                .style(style::filter(true))
                .on_press(Message::Need(f.id.clone())),
            );
        }
        if self.need.len() > 1 {
            bar = bar.push(
                button(text("Clear all").size(13).height(FILL).align_y(Alignment::Center))
                    .height(30)
                    .padding([0, 6])
                    .style(style::link)
                    .on_press(Message::ClearNeeds),
            );
        }
        let mut menu = column![bar.wrap().vertical_spacing(8)].spacing(8);
        if self.features_open {
            menu = menu.push(self.feature_menu(&features));
        }
        Some(menu.into())
    }

    /// The open Features menu: a field to find one by name, and a box to
    /// tick for each, with how many apps here are known to have it.
    fn feature_menu<'a>(&'a self, features: &[(&'a Feature, Option<usize>)]) -> Element<'a, Message> {
        let typed = self.feature_find.trim().to_lowercase();
        let mut list = Column::new().spacing(2);
        let mut any = false;
        for &(f, apps) in features.iter().filter(|(f, _)| finds(f, &typed)) {
            any = true;
            list = list.push(self.feature_row(f, apps));
        }
        let find = text_input("Find a feature", &self.feature_find)
            .on_input(Message::FindFeature)
            .padding([7, 12])
            .size(13.5)
            .style(style::search);
        let mut body = column![
            find,
            container(scrolled(list.padding(iced::Padding {
                right: style::SCROLLBAR_GAP,
                ..iced::Padding::ZERO
            })))
            .max_height(260)
        ]
        .spacing(8);
        if !any {
            body = body.push(faint("No feature by that name here.").size(12.5));
        }
        if self.need.len() >= search::MOST_FEATURES {
            body = body.push(faint(wording::too_many_features()).size(12.5));
        }
        container(body).padding(10).width(340).style(style::panel).into()
    }

    /// A feature's box to tick, with what the feature is on hover. Once
    /// [`search::MOST_FEATURES`] are picked, the others cannot be.
    fn feature_row<'a>(&self, f: &'a Feature, apps: Option<usize>) -> Element<'a, Message> {
        let id = f.id.clone();
        let check = checkbox(self.need.contains(&f.id))
            .label(f.name.as_str())
            .text_size(13.5)
            .width(FILL)
            .on_toggle_maybe(self.can_press(&f.id).then_some(move |_| Message::Need(id.clone())));
        let row = container(
            row![check, faint(apps.map(|n| n.to_string()).unwrap_or_default()).size(12.5)]
                .spacing(10)
                .align_y(Alignment::Center),
        )
        .padding([5, 6]);
        match &f.description {
            Some(d) => tooltip(
                row,
                container(text(d.as_str()).size(12))
                    .padding([7, 10])
                    .max_width(320)
                    .style(style::hint),
                tooltip::Position::Right,
            )
            .gap(6)
            .delay(HINT_DELAY)
            .into(),
            None => row.into(),
        }
    }
}

/// Whether the feature `f` is found by the lowercase words `typed`, by its
/// name or another word for it.
fn finds(f: &Feature, typed: &str) -> bool {
    typed.is_empty()
        || std::iter::once(&f.name)
            .chain(&f.aliases)
            .any(|w| w.to_lowercase().contains(typed))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four features, and claims for a few terminals and editors, on a Mac:
    /// one claim holds only on Linux and macOS.
    fn opened() -> Rustyard {
        let dir = std::env::temp_dir().join(format!("rustyard-gui-needs-test-{}", std::process::id()));
        let mut app = Rustyard::boot_in(Paths::under(dir)).0;
        app.index = Arc::new(crate::cli::tests::featured());
        app.host.platform.os = Os::Macos;
        app
    }

    fn menu_ids(app: &Rustyard) -> Vec<&str> {
        app.menu_features().iter().map(|(f, _)| f.id.as_str()).collect()
    }

    fn listed(app: &Rustyard) -> Vec<String> {
        let apps = match app.query.is_empty() {
            true => app.browsed().0,
            false => app.found(usize::MAX).2.into_iter().map(|(a, _)| a).collect(),
        };
        apps.iter().map(|a| a.id().to_string()).collect()
    }

    fn unknown(app: &Rustyard) -> Unknown {
        match app.query.is_empty() {
            true => app.browsed().1,
            false => app.found(usize::MAX).3,
        }
    }

    #[test]
    fn the_menu_lists_only_features_some_app_is_known_to_have() {
        let mut app = opened();
        Arc::make_mut(&mut app.index).features.push(Feature {
            id: "tabs".into(),
            name: "Tabs".into(),
            aliases: Vec::new(),
            applies_to: Vec::new(),
            description: None,
            renamed_from: Vec::new(),
        });
        let _ = app.update(Message::Query("terminal".into()));
        assert_eq!(
            menu_ids(&app),
            ["gpu-rendering", "splits", "terminal-images"],
            "the most known first, and none for tabs, which no app claims"
        );
        assert!(app.feature_filters().is_some());

        Arc::make_mut(&mut app.index).features.clear();
        assert!(menu_ids(&app).is_empty());
        assert!(app.feature_filters().is_none(), "no row at all");
        let _ = app.view();
    }

    #[test]
    fn search_results_offer_what_the_apps_found_are_known_to_have() {
        let mut app = opened();
        let _ = app.update(Message::Query("editor".into()));
        let editor: Vec<String> = menu_ids(&app).into_iter().map(str::to_string).collect();
        assert!(editor.contains(&"vim-keybindings".to_string()), "{editor:?}");
        assert!(
            !editor.contains(&"gpu-rendering".to_string()),
            "no editor found claims it: {editor:?}"
        );
        let _ = app.update(Message::Need("vim-keybindings".into()));
        let _ = app.update(Message::Query("terminal".into()));
        assert_eq!(
            menu_ids(&app)[0],
            "vim-keybindings",
            "a picked feature stays while the words change"
        );
        assert!(menu_ids(&app).contains(&"gpu-rendering"));
    }

    #[test]
    fn a_category_offers_only_the_features_that_apply_to_it() {
        let mut app = opened();
        let _ = app.update(Message::Category(Some("terminal".into())));
        assert_eq!(menu_ids(&app), ["gpu-rendering", "splits", "terminal-images"]);
    }

    #[test]
    fn a_category_offers_only_features_some_app_in_it_is_known_to_have() {
        let mut app = opened();
        let _ = app.update(Message::Category(Some("development".into())));
        assert_eq!(
            menu_ids(&app),
            ["vim-keybindings"],
            "split panes apply to development, but only terminals claim them"
        );
        let _ = app.update(Message::Category(Some("games".into())));
        assert!(menu_ids(&app).is_empty());
        assert!(app.feature_filters().is_none());
    }

    #[test]
    fn a_pressed_feature_no_app_has_any_longer_is_released_by_a_sync() {
        let mut app = opened();
        let _ = app.update(Message::Category(Some("terminal".into())));
        let _ = app.update(Message::Need("splits".into()));
        let _ = app.update(Message::Need("gpu-rendering".into()));
        let mut synced = (*app.index).clone();
        for a in &mut synced.apps {
            a.meta.features.retain(|c| c.feature != "splits");
        }
        Arc::make_mut(&mut app.index).apps = synced.apps.clone();
        assert_eq!(
            menu_ids(&app)[0],
            "splits",
            "a picked feature stays in the menu, so it can be taken off"
        );
        let _ = app.update(Message::Synced(Ok(Some(synced))));
        assert_eq!(app.need, ["gpu-rendering"]);
        assert!(!menu_ids(&app).contains(&"splits"));
    }

    #[test]
    fn the_menu_counts_the_apps_known_to_have_each_and_finds_one_by_name() {
        let mut app = opened();
        let _ = app.update(Message::Category(Some("terminal".into())));
        let counts: Vec<(&str, Option<usize>)> = app.menu_features().iter().map(|(f, n)| (f.id.as_str(), *n)).collect();
        assert_eq!(
            counts,
            [
                ("gpu-rendering", Some(3)),
                ("splits", Some(2)),
                ("terminal-images", Some(1))
            ]
        );
        assert!(!app.features_open);
        let _ = app.update(Message::ToggleFeatures);
        assert!(app.features_open);
        let _ = app.update(Message::FindFeature("SPLIT".into()));
        let _ = app.view();
        let splits = app.index.feature("splits").unwrap();
        assert!(finds(splits, "split") && !finds(splits, "gpu"));
        assert!(
            splits.aliases.iter().all(|a| finds(splits, &a.to_lowercase())),
            "found by its other words too"
        );
        let _ = app.update(Message::Need("splits".into()));
        assert_eq!(app.need, ["splits"]);
        let _ = app.update(Message::ToggleFeatures);
        assert!(!app.features_open);
        assert!(app.feature_find.is_empty(), "closed, the words typed go");
        let _ = app.update(Message::ToggleFeatures);
        let _ = app.update(Message::Nav(Page::Discover));
        assert!(!app.features_open, "another page starts with the menu closed");
    }

    #[test]
    fn the_menu_counts_only_claims_for_this_system() {
        let mut app = opened();
        app.host.platform.os = Os::Windows;
        let _ = app.update(Message::Category(Some("terminal".into())));
        assert_eq!(
            menu_ids(&app),
            ["gpu-rendering", "splits"],
            "images in the terminal are claimed only on Linux and macOS"
        );
    }

    #[test]
    fn at_most_ten_features_can_be_pressed_and_the_rest_say_so() {
        let mut app = opened();
        let _ = app.update(Message::Query("terminal".into()));
        app.need = (0..search::MOST_FEATURES).map(|i| format!("f{i}")).collect();
        assert!(!app.can_press("splits"));
        assert!(app.can_press("f3"), "a pressed one can be released");
        let _ = app.update(Message::Need("splits".into()));
        assert_eq!(app.need.len(), search::MOST_FEATURES);
        let _ = app.update(Message::ToggleFeatures);
        let _ = app.view();
        let _ = app.update(Message::Need("f3".into()));
        assert!(app.can_press("splits"));
    }

    #[test]
    fn closing_the_categories_releases_the_features() {
        let mut app = opened();
        let _ = app.update(Message::Category(Some("terminal".into())));
        let _ = app.update(Message::Need("splits".into()));
        let _ = app.update(Message::ToggleCategories);
        assert_eq!(app.page, Page::Discover);
        let _ = app.update(Message::Category(Some("development".into())));
        let _ = app.update(Message::Category(Some("terminal".into())));
        assert!(app.need.is_empty(), "another page starts without them");
    }

    #[test]
    fn an_empty_list_says_what_left_it_empty() {
        let mut app = opened();
        let _ = app.update(Message::Query("zzqqxxnothing".into()));
        let _ = app.update(Message::Need("splits".into()));
        assert!(listed(&app).is_empty());
        assert_eq!(
            app.nothing_listed(),
            apps::nothing_found("zzqqxxnothing"),
            "the words find nothing"
        );

        let _ = app.update(Message::Query("terminal".into()));
        let _ = app.update(Message::Need("vim-keybindings".into()));
        assert!(listed(&app).is_empty());
        assert_eq!(
            app.nothing_listed(),
            "No app known to have Split panes and Vim keybindings matches this search."
        );

        let _ = app.update(Message::Category(Some("terminal".into())));
        for a in &mut Arc::make_mut(&mut app.index).apps {
            a.manifest.gui = false;
        }
        let _ = app.update(Message::DesktopOnly(true));
        assert_eq!(app.need, ["splits"], "no terminal is known to have Vim keybindings");
        assert!(listed(&app).is_empty());
        assert_eq!(
            app.nothing_listed(),
            "No app known to have Split panes matches this search. Turn off “Desktop apps only” to see the rest."
        );
        let _ = app.update(Message::DesktopOnly(false));
        assert!(!listed(&app).is_empty());
        let _ = app.view();
    }

    #[test]
    fn the_unknown_line_and_its_button_speak_of_one_app_as_one() {
        assert_eq!(
            unknown_button(Unknown { left_out: 1, listed: 0 }),
            ("Show it too", true)
        );
        assert_eq!(
            unknown_button(Unknown { left_out: 3, listed: 0 }),
            ("Show them too", true)
        );
        assert_eq!(unknown_button(Unknown { left_out: 0, listed: 1 }), ("Hide it", false));
        assert_eq!(unknown_button(Unknown { left_out: 0, listed: 2 }), ("Hide them", false));
        let mut app = opened();
        let _ = app.update(Message::Query("terminal".into()));
        let _ = app.update(Message::Need("splits".into()));
        let one = Unknown { left_out: 0, listed: 1 };
        assert_eq!(
            app.unknown_line(2, one),
            wording::unknown_line(&app.index, &app.need, 1, 2, true)
        );
    }

    #[test]
    fn picking_features_narrows_the_results_to_apps_known_to_have_them_all() {
        let mut app = opened();
        let _ = app.update(Message::Query("terminal".into()));
        let everything = listed(&app);
        let _ = app.update(Message::Need("gpu-rendering".into()));
        let gpu = listed(&app);
        assert!(gpu.len() < everything.len());
        assert!(
            gpu.iter()
                .all(|id| ["alacritty", "wezterm", "rio"].contains(&id.as_str()))
        );
        let _ = app.update(Message::Need("splits".into()));
        assert_eq!(
            listed(&app),
            ["wezterm", "rio"],
            "all fully first, alacritty lacks splits"
        );
        let _ = app.view();
        let _ = app.update(Message::Need("splits".into()));
        assert_eq!(listed(&app), gpu, "pressed again, it is released");
        let _ = app.update(Message::ClearNeeds);
        assert_eq!(listed(&app), everything);
    }

    #[test]
    fn a_category_page_with_features_picked_lists_only_apps_known_to_have_them() {
        let mut app = opened();
        let _ = app.update(Message::Category(Some("terminal".into())));
        let _ = app.update(Message::Need("splits".into()));
        assert_eq!(listed(&app), ["wezterm", "rio"]);
        let _ = app.view();
    }

    #[test]
    fn apps_left_out_as_unknown_are_counted_and_can_be_shown() {
        let mut app = opened();
        let _ = app.update(Message::Query("terminal".into()));
        let _ = app.update(Message::Need("splits".into()));
        let left_out = unknown(&app).left_out;
        assert!(left_out > 1);
        assert_eq!(
            app.unknown_line(2, unknown(&app)).unwrap(),
            format!("{left_out} more apps have no claim yet for Split panes: unknown, not missing.")
        );
        assert_eq!(
            app.unknown_line(0, Unknown { left_out: 1, listed: 0 }).unwrap(),
            "1 app has no claim yet for Split panes: unknown, not missing."
        );

        let _ = app.update(Message::IncludeUnknown(true));
        assert_eq!(listed(&app).len(), 2 + left_out);
        assert_eq!(listed(&app)[..2], ["wezterm", "rio"], "the known ones first");
        assert_eq!(
            unknown(&app),
            Unknown {
                left_out: 0,
                listed: left_out
            }
        );
        assert_eq!(
            app.unknown_line(2, unknown(&app)).unwrap(),
            format!("{left_out} of these apps have no claim yet for Split panes: unknown, not missing.")
        );
        let _ = app.view();

        let _ = app.update(Message::Need("gpu-rendering".into()));
        assert!(app.include_unknown, "kept while features are pressed");
        let _ = app.update(Message::ClearNeeds);
        assert!(!app.include_unknown);
        assert!(app.unknown_line(listed(&app).len(), unknown(&app)).is_none());
    }

    #[test]
    fn changing_category_releases_the_features_that_do_not_apply() {
        let mut app = opened();
        let _ = app.update(Message::Query("editor".into()));
        let _ = app.update(Message::Need("vim-keybindings".into()));
        let _ = app.update(Message::Need("gpu-rendering".into()));
        let _ = app.update(Message::Category(Some("terminal".into())));
        assert_eq!(app.need, ["gpu-rendering"]);
        let _ = app.update(Message::Category(None));
        assert_eq!(app.need, ["gpu-rendering"], "every feature applies to all apps");
        let _ = app.update(Message::Nav(Page::Discover));
        assert!(app.need.is_empty(), "another page starts without them");
    }

    #[test]
    fn emptying_the_search_releases_the_features() {
        let mut app = opened();
        let _ = app.update(Message::Query("terminal".into()));
        let _ = app.update(Message::Need("splits".into()));
        let _ = app.update(Message::Query("terminals".into()));
        assert_eq!(app.need, ["splits"], "kept while the words change");
        let _ = app.update(Message::Query(" ".into()));
        assert!(app.need.is_empty());
    }

    #[test]
    fn each_row_says_what_it_has_only_in_part_or_is_unknown() {
        let mut app = opened();
        let id = |app: &Rustyard, id: &str| app.index.app(id).unwrap().clone();
        let (wezterm, rio, ripgrep) = (id(&app, "wezterm"), id(&app, "rio"), id(&app, "ripgrep"));
        assert_eq!(app.coverage_note(&rio), None, "nothing pressed");
        let _ = app.update(Message::Query("terminal".into()));
        let _ = app.update(Message::Need("splits".into()));
        assert_eq!(app.coverage_note(&wezterm), None, "it has them all");
        assert_eq!(app.coverage_note(&rio).as_deref(), Some("Split panes partly"));
        assert_eq!(app.coverage_note(&ripgrep).as_deref(), Some("Split panes unknown"));
        let _ = app.update(Message::Need("gpu-rendering".into()));
        let _ = app.update(Message::Need("vim-keybindings".into()));
        assert_eq!(
            app.coverage_note(&rio).as_deref(),
            Some("Split panes partly, Vim keybindings unknown")
        );
    }

    #[test]
    fn a_card_cuts_the_feature_names_and_keeps_how_much_is_known() {
        let mut app = opened();
        let rio = app.index.app("rio").unwrap().clone();
        let _ = app.update(Message::Query("terminal".into()));
        let _ = app.update(Message::Need("splits".into()));
        let _ = app.update(Message::Need("vim-keybindings".into()));
        let _ = app.update(Message::Need("terminal-images".into()));
        let whole = app.coverage_parts(&rio, 100);
        assert_eq!(
            whole,
            [
                ("Split panes partly".to_string(), "Split panes partly".to_string()),
                (
                    "Vim keybindings and Images in the terminal unknown".to_string(),
                    "Vim keybindings and Images in the terminal unknown".to_string()
                ),
            ]
        );
        let cut = app.coverage_parts(&rio, 26);
        assert_eq!(cut[0].0, "Split panes partly");
        assert_eq!(cut[1].0, "Vim keybindings a… unknown");
        assert_eq!(cut[1].1, whole[1].1, "the whole note stays for the hover");
        assert_eq!(cut_names("Split panes partly", "Split panes", 10), "Spl… partly");
    }
}
