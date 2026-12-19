//! The front page's catalog: search, category and system filters, sort, and
//! the best matches dropped down under the search as the visitor types.
//! Nothing typed here leaves the browser.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;

use js_sys::{Array, JsString, Object};
use rustyard_core::manifest::Relation;
use wasm_bindgen::JsCast;
use web_sys::{
    Document, Element, FocusOptions, HtmlElement, HtmlInputElement, HtmlSelectElement, KeyboardEvent, Node,
    ScrollBehavior, ScrollIntoViewOptions, Url, Window,
};

use crate::dom::{data, elements, first, on};
use crate::search::{Search, parse_os};

const PAGE: usize = 24;
const DROP_IN: (&str, &str) = ("Drop-in for ", "Same job, same way of working.");
const SIMILAR: (&str, &str) = ("Like ", "Covers much of the same, but works its own way.");

struct Card {
    el: HtmlElement,
    /// What the card says it replaces, which follows what the search matched.
    old: HtmlElement,
    /// "Drop-in for " or "Like " before `old`.
    lead: Option<HtmlElement>,
    names: String,
    partial: bool,
}

struct Hit {
    id: String,
    category: Option<String>,
    /// The program searched for, and whether this is a partial alternative to it.
    replaces: Option<(String, bool)>,
}

struct Catalog {
    window: Window,
    document: Document,
    grid: Element,
    count: Element,
    none: HtmlElement,
    shelves: Vec<HtmlElement>,
    cat_chips: Vec<HtmlElement>,
    os_chips: Vec<HtmlElement>,
    sort: Option<HtmlSelectElement>,
    /// The sort's first choice: the search's own ranking while something is
    /// typed, the page's order otherwise.
    sort_default: Option<HtmlElement>,
    more: Option<HtmlElement>,
    input: Option<HtmlInputElement>,
    /// The search in the catalog's own bar. It always shows what `input` shows.
    filter: Option<HtmlInputElement>,
    suggest: Option<HtmlElement>,
    /// The cards in the page's own order.
    all: Vec<HtmlElement>,
    cards: HashMap<String, Card>,
    system: &'static str,
    search: Option<Search>,
    limit: Cell<usize>,
    category: RefCell<String>,
    os: RefCell<String>,
    active: Cell<i64>,
}

pub fn start(window: &Window, document: &Document, system: &'static str) {
    let Some(grid) = document.get_element_by_id("grid") else {
        return;
    };
    let by_id = |id: &str| document.get_element_by_id(id);
    let html = |id: &str| by_id(id).and_then(|el| el.dyn_into::<HtmlElement>().ok());
    let (Some(count), Some(none)) = (by_id("count"), html("none")) else {
        return;
    };
    let field = |id: &str| by_id(id).and_then(|el| el.dyn_into::<HtmlInputElement>().ok());
    let (input, filter) = (field("q"), field("filter"));
    let children = grid.children();
    let all: Vec<HtmlElement> = (0..children.length())
        .filter_map(|i| children.item(i)?.dyn_into().ok())
        .collect();
    let cards = all
        .iter()
        .filter_map(|el| {
            let old: HtmlElement = first(el.query_selector(".what s"))?;
            let card = Card {
                el: el.clone(),
                lead: first(el.query_selector(".what .lead")),
                names: old.text_content().unwrap_or_default(),
                partial: old.class_list().contains("partial"),
                old,
            };
            Some((data(el, "id")?, card))
        })
        .collect();
    let params = Url::new(&window.location().href().unwrap_or_default())
        .ok()
        .map(|url| url.search_params());
    let param = |key: &str| params.as_ref().and_then(|p| p.get(key)).unwrap_or_default();
    let fields: Vec<&HtmlInputElement> = [&input, &filter].into_iter().flatten().collect();
    let search = if fields.is_empty() {
        None
    } else {
        load_search(document, &fields)
    };
    let catalog = Rc::new(Catalog {
        window: window.clone(),
        document: document.clone(),
        shelves: elements(document.query_selector_all(".shelf")),
        cat_chips: elements(document.query_selector_all(".filters [data-category]")),
        os_chips: elements(document.query_selector_all(".filters [data-os]")),
        sort: by_id("sort").and_then(|el| el.dyn_into().ok()),
        sort_default: html("sort-default"),
        more: html("more"),
        suggest: html("suggest"),
        grid,
        count,
        none,
        input,
        filter,
        all,
        cards,
        system,
        search,
        limit: Cell::new(PAGE),
        category: RefCell::new(param("category")),
        os: RefCell::new(String::new()),
        active: Cell::new(-1),
    });
    catalog.listen();
    let category = catalog.category.borrow().clone();
    if !catalog
        .cat_chips
        .iter()
        .any(|c| data(c, "category").as_deref() == Some(&category))
    {
        catalog.category.replace(String::new());
    }
    catalog.press_categories();
    // Keep what the visitor typed while the page loaded.
    if catalog.search.is_some() {
        match catalog.fields().find(|f| !f.value().is_empty()) {
            Some(typed) => catalog.mirror(typed),
            None => {
                for field in catalog.fields() {
                    field.set_value(&param("q"));
                }
            }
        }
    }
    // Also with nothing typed: apps for this system come first, as in the app.
    catalog.show();
}

fn load_search(document: &Document, fields: &[&HtmlInputElement]) -> Option<Search> {
    let data = document.get_element_by_id("search-data")?.text_content()?;
    match Search::new(&data) {
        Ok(search) => Some(search),
        Err(_) => {
            web_sys::console::error_1(&"search did not load".into());
            for field in fields {
                field.set_disabled(true);
                field.set_value("");
                field.set_placeholder("Search did not load");
            }
            None
        }
    }
}

fn js_trim(s: &str) -> String {
    JsString::from(s).trim().into()
}

fn locale_compare(a: &str, b: &str) -> Ordering {
    JsString::from(a)
        .locale_compare(b, &Array::new(), &Object::new())
        .cmp(&0)
}

/// `Number(s)`, as the sort reads `data-stars`.
fn number(s: Option<String>) -> f64 {
    wasm_bindgen::JsValue::from_str(&s.unwrap_or_default()).unchecked_into_f64()
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// What the count line says about `n` shown cards.
fn total(n: usize, query: &str, limit: usize) -> String {
    let total = if query.is_empty() {
        plural(n, "application", "applications")
    } else {
        format!("{} for “{query}”", plural(n, "result", "results"))
    };
    if n > limit {
        format!("Showing {limit} of {total}")
    } else {
        total
    }
}

impl Catalog {
    fn fields(&self) -> impl Iterator<Item = &HtmlInputElement> {
        [&self.input, &self.filter].into_iter().flatten()
    }

    fn query(&self) -> String {
        self.fields().next().map(|f| f.value()).unwrap_or_default()
    }

    /// Shows what was typed in `from` in the other search too.
    fn mirror(&self, from: &HtmlInputElement) {
        let value = from.value();
        for field in self.fields().filter(|f| !f.is_same_node(Some(from))) {
            field.set_value(&value);
        }
    }

    fn hits(&self, query: &str) -> Vec<Hit> {
        let Some(search) = &self.search else {
            return self
                .all
                .iter()
                .map(|el| Hit {
                    id: data(el, "id").unwrap_or_default(),
                    category: data(el, "category"),
                    replaces: None,
                })
                .collect();
        };
        search
            .hits(query, parse_os(self.system))
            .into_iter()
            .map(|h| Hit {
                id: h.app.id().to_string(),
                category: h.app.manifest.category.clone(),
                replaces: h.replaces.map(|(name, relation)| (name, relation == Relation::Partial)),
            })
            .collect()
    }

    fn show(self: &Rc<Self>) {
        let query = self.query();
        let (category, os) = (self.category.borrow().clone(), self.os.borrow().clone());
        let mut shown = Vec::new();
        for hit in self.hits(&query) {
            let Some(card) = self.cards.get(&hit.id) else {
                continue;
            };
            if !category.is_empty() && hit.category.as_deref() != Some(&category) {
                continue;
            }
            if !os.is_empty() && !data(&card.el, "os").unwrap_or_default().split(' ').any(|o| o == os) {
                continue;
            }
            // Like the app: name what the search matched, and how closely.
            let (names, partial) = match &hit.replaces {
                Some((name, partial)) => (name.as_str(), *partial),
                None => (card.names.as_str(), card.partial),
            };
            card.old.set_text_content(Some(names));
            let _ = card.old.class_list().toggle_with_force("partial", partial);
            if let Some(lead) = &card.lead {
                let (words, meaning) = if partial { SIMILAR } else { DROP_IN };
                lead.set_text_content(Some(words));
                lead.set_title(meaning);
            }
            shown.push(card.el.clone());
        }
        let query = js_trim(&query);
        self.offer(&query, &shown[..shown.len().min(3)], shown.len());
        let key = |el: &HtmlElement, k: &str| data(el, k);
        match self.sort.as_ref().map(|s| s.value()).as_deref() {
            Some("stars") => shown.sort_by(|a, b| {
                (number(key(b, "stars")) - number(key(a, "stars")))
                    .partial_cmp(&0.0)
                    .unwrap_or(Ordering::Equal)
            }),
            Some("updated") => shown.sort_by(|a, b| {
                locale_compare(
                    &key(b, "updated").unwrap_or_default(),
                    &key(a, "updated").unwrap_or_default(),
                )
            }),
            Some("name") => shown.sort_by(|a, b| {
                locale_compare(&key(a, "name").unwrap_or_default(), &key(b, "name").unwrap_or_default())
            }),
            _ => {}
        }
        let limit = self.limit.get();
        let page: Array = shown.iter().take(limit).collect();
        self.grid.replace_children_with_node(&page);
        let n = shown.len();
        self.count.set_text_content(Some(&total(n, &query, limit)));
        if let Some(option) = &self.sort_default {
            option.set_text_content(Some(if query.is_empty() { "Suggested" } else { "Best match" }));
        }
        if let Some(more) = &self.more {
            more.set_hidden(n <= limit);
            let next = (PAGE as i64).min(n as i64 - limit as i64);
            more.set_text_content(Some(&format!("Show {next} more")));
        }
        self.none.set_hidden(n > 0);
        for shelf in &self.shelves {
            shelf.set_hidden(!query.is_empty());
        }
    }

    fn options(&self) -> Vec<Element> {
        let Some(suggest) = &self.suggest else {
            return Vec::new();
        };
        let children = suggest.children();
        (0..children.length()).filter_map(|i| children.item(i)).collect()
    }

    fn close(&self) {
        let Some(suggest) = &self.suggest else {
            return;
        };
        suggest.set_hidden(true);
        if let Some(input) = &self.input {
            let _ = input.set_attribute("aria-expanded", "false");
            let _ = input.remove_attribute("aria-activedescendant");
        }
        self.active.set(-1);
    }

    fn mark(&self, i: i64) {
        let all = self.options();
        if all.is_empty() {
            return;
        }
        let active = (i + all.len() as i64).rem_euclid(all.len() as i64);
        self.active.set(active);
        for (j, option) in all.iter().enumerate() {
            let _ = option.set_attribute("aria-selected", if j as i64 == active { "true" } else { "false" });
        }
        if let Some(input) = &self.input {
            let _ = input.set_attribute("aria-activedescendant", &all[active as usize].id());
        }
    }

    fn option(&self, id: &str, href: &str, parts: &[&Node]) -> Option<Element> {
        let li = self.document.create_element("li").ok()?;
        li.set_id(id);
        let _ = li.set_attribute("role", "option");
        let _ = li.set_attribute("aria-selected", "false");
        let a = self.document.create_element("a").ok()?;
        let _ = a.set_attribute("href", href);
        let _ = a.set_attribute("tabindex", "-1");
        for part in parts {
            let _ = a.append_with_node_1(part);
        }
        let _ = li.append_with_node_1(&a);
        Some(li)
    }

    fn span(&self, class: &str, text: &str) -> Option<Element> {
        let span = self.document.create_element("span").ok()?;
        span.set_class_name(class);
        if !text.is_empty() {
            span.set_text_content(Some(text));
        }
        Some(span)
    }

    fn offer(&self, query: &str, top: &[HtmlElement], total: usize) {
        let (Some(suggest), Some(input)) = (&self.suggest, &self.input) else {
            return;
        };
        let focused = self
            .document
            .active_element()
            .is_some_and(|a| a.is_same_node(Some(input)));
        if query.is_empty() || self.search.is_none() || !focused {
            return self.close();
        }
        let rows = Array::new();
        for (i, el) in top.iter().enumerate() {
            let tile: Option<Element> = first(el.query_selector(".tile"))
                .and_then(|t: Element| t.clone_node_with_deep(true).ok()?.dyn_into().ok());
            let strong: Option<Node> =
                first::<Element>(el.query_selector(".what strong")).and_then(|s| s.clone_node_with_deep(true).ok());
            let old = first::<Element>(el.query_selector(".what s"))
                .and_then(|s| s.text_content())
                .unwrap_or_default();
            let (Some(tile), Some(strong), Some(text), Some(what)) = (
                tile,
                strong,
                self.span("text", ""),
                self.span("for", &format!("for {old}")),
            ) else {
                continue;
            };
            let _ = tile.remove_attribute("loading");
            let _ = text.append_with_node_2(&strong, &what);
            let href = el.get_attribute("href").unwrap_or_default();
            if let Some(row) = self.option(&format!("suggest-{i}"), &href, &[&tile, &text]) {
                rows.push(&row);
            }
        }
        let label = if total > 0 {
            format!("See all {}", plural(total, "result", "results"))
        } else {
            format!("Nothing found for “{query}”")
        };
        if let Some(row) = self
            .span("all", &label)
            .and_then(|all| self.option("suggest-all", "#apps", &[&all]))
        {
            rows.push(&row);
        }
        suggest.replace_children_with_node(&rows);
        suggest.set_hidden(false);
        let _ = input.set_attribute("aria-expanded", "true");
        self.active.set(-1);
        let _ = input.remove_attribute("aria-activedescendant");
    }

    /// Keeps the search and category in the address, for sharing and Back.
    fn remember(&self) {
        let Ok(url) = Url::new(&self.window.location().href().unwrap_or_default()) else {
            return;
        };
        let q = self.query();
        let category = self.category.borrow().clone();
        for (key, value) in [("q", q), ("category", category)] {
            if value.is_empty() {
                url.search_params().delete(key);
            } else {
                url.search_params().set(key, &value);
            }
        }
        if let Ok(history) = self.window.history() {
            let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url.href()));
        }
    }

    fn fresh(self: &Rc<Self>) {
        self.limit.set(PAGE);
        self.show();
    }

    fn press(chips: &[HtmlElement], key: &str, value: &str) {
        for chip in chips {
            let on = data(chip, key).as_deref() == Some(value);
            let _ = chip.set_attribute("aria-pressed", if on { "true" } else { "false" });
        }
    }

    fn press_categories(&self) {
        Self::press(&self.cat_chips, "category", &self.category.borrow());
    }

    fn pick(self: &Rc<Self>, value: String) {
        self.limit.set(PAGE);
        self.category.replace(value);
        self.press_categories();
        self.remember();
        self.show();
    }

    fn scroll_to_apps(&self) {
        if let Some(apps) = self.document.get_element_by_id("apps") {
            let options = ScrollIntoViewOptions::new();
            options.set_behavior(ScrollBehavior::Smooth);
            apps.scroll_into_view_with_scroll_into_view_options(&options);
        }
    }

    fn listen(self: &Rc<Self>) {
        let still = FocusOptions::new();
        still.set_prevent_scroll(true);
        if let Some(more) = &self.more {
            let (c, still) = (self.clone(), still.clone());
            on(more, "click", move |_| {
                let next = c.grid.children().length();
                c.limit.set(c.limit.get() + PAGE);
                c.show();
                if let Some(el) = c
                    .grid
                    .children()
                    .item(next)
                    .and_then(|el| el.dyn_into::<HtmlElement>().ok())
                {
                    let _ = el.focus_with_options(&still);
                }
            });
        }
        for field in self.fields() {
            let (c, from) = (self.clone(), field.clone());
            on(field, "input", move |_| {
                c.mirror(&from);
                c.remember();
                c.fresh();
            });
            if let Some(form) = field.form() {
                let c = self.clone();
                on(&form, "submit", move |e| {
                    e.prevent_default();
                    c.scroll_to_apps();
                });
            }
        }
        if let Some(input) = &self.input {
            let c = self.clone();
            on(input, "focus", move |_| c.show());
            let c = self.clone();
            on(input, "blur", move |_| c.close());
            let c = self.clone();
            on(input, "keydown", move |e| {
                if c.suggest.as_ref().is_none_or(|s| s.hidden()) {
                    return;
                }
                let Some(key) = e.dyn_ref::<KeyboardEvent>().map(|k| k.key()) else {
                    return;
                };
                match key.as_str() {
                    "ArrowDown" | "ArrowUp" => {
                        e.prevent_default();
                        c.mark(c.active.get() + if key == "ArrowDown" { 1 } else { -1 });
                    }
                    "Escape" => {
                        e.prevent_default();
                        c.close();
                    }
                    "Enter" if c.active.get() >= 0 => {
                        e.prevent_default();
                        let link = c
                            .options()
                            .get(c.active.get() as usize)
                            .and_then(|o| first::<HtmlElement>(o.query_selector("a")));
                        if let Some(link) = link {
                            link.click();
                        }
                    }
                    _ => {}
                }
            });
        }
        if let Some(suggest) = &self.suggest {
            // Pressing a match must not blur the search first, or the list
            // would close before the click lands.
            on(suggest, "mousedown", |e| e.prevent_default());
            let c = self.clone();
            on(suggest, "click", move |e| {
                let to_all = e
                    .target()
                    .and_then(|t| t.dyn_into::<Element>().ok())
                    .and_then(|t| t.closest(r##"a[href="#apps"]"##).ok().flatten());
                if to_all.is_some() {
                    c.close();
                }
            });
        }
        for chip in &self.cat_chips {
            let c = self.clone();
            let value = data(chip, "category").unwrap_or_default();
            on(chip, "click", move |_| c.pick(value.clone()));
        }
        for chip in &self.os_chips {
            let c = self.clone();
            let value = data(chip, "os").unwrap_or_default();
            on(chip, "click", move |_| {
                c.os.replace(value.clone());
                Self::press(&c.os_chips, "os", &value);
                c.fresh();
            });
        }
        if let Some(sort) = &self.sort {
            let c = self.clone();
            on(sort, "change", move |_| c.fresh());
        }
        // The hero's category links filter in place instead of reloading, and
        // keyboard focus moves along to the filter they set.
        for link in elements::<Element>(self.document.query_selector_all(".cats [data-category]")) {
            let (c, still) = (self.clone(), still.clone());
            let value = data(&link, "category").unwrap_or_default();
            on(&link, "click", move |e| {
                e.prevent_default();
                c.pick(value.clone());
                c.scroll_to_apps();
                let category = c.category.borrow().clone();
                if let Some(chip) = c
                    .cat_chips
                    .iter()
                    .find(|chip| data(chip, "category").as_deref() == Some(&category))
                {
                    let _ = chip.focus_with_options(&still);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_like_the_page_did() {
        assert_eq!(total(1, "", 24), "1 application");
        assert_eq!(total(30, "", 24), "Showing 24 of 30 applications");
        assert_eq!(total(1, "grep", 24), "1 result for “grep”");
        assert_eq!(total(0, "zzz", 24), "0 results for “zzz”");
        assert_eq!(total(48, "git", 24), "Showing 24 of 48 results for “git”");
    }
}
