//! The moon/sun button. Until the visitor picks a theme the stylesheet
//! follows the device's light or dark mode by itself; a pick that differs
//! from the device is kept in `localStorage` and set as `data-theme`.

use std::rc::Rc;

use js_sys::{Array, Function, Object, Promise, Reflect};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Document, Element, HtmlElement, MediaQueryList, Storage, Window};

use crate::dom::{elements, on};

const KEY: &str = "rustyard-theme";

struct Theme {
    window: Window,
    document: Document,
    root: Element,
    device: MediaQueryList,
    buttons: Vec<HtmlElement>,
}

pub fn start(window: &Window, document: &Document) {
    let Some(root) = document.document_element() else {
        return;
    };
    let Ok(Some(device)) = window.match_media("(prefers-color-scheme: dark)") else {
        return;
    };
    let theme = Rc::new(Theme {
        window: window.clone(),
        document: document.clone(),
        root,
        device,
        buttons: elements(document.query_selector_all(".theme-toggle")),
    });
    if let Some(chosen) = theme.chosen() {
        let _ = theme.root.set_attribute("data-theme", chosen);
    }
    for button in &theme.buttons {
        button.set_hidden(false);
        theme.label(button);
        let (theme, button) = (theme.clone(), button.clone());
        on(&button.clone(), "click", move |_| theme.toggle(&button));
    }
    let relabel = theme.clone();
    on(&theme.device, "change", move |_| {
        for button in &relabel.buttons {
            relabel.label(button);
        }
    });
}

fn parse(theme: &str) -> Option<&'static str> {
    match theme {
        "dark" => Some("dark"),
        "light" => Some("light"),
        _ => None,
    }
}

impl Theme {
    fn storage(&self) -> Option<Storage> {
        self.window.local_storage().ok().flatten()
    }

    fn chosen(&self) -> Option<&'static str> {
        parse(&self.storage()?.get_item(KEY).ok().flatten()?)
    }

    fn device(&self) -> &'static str {
        if self.device.matches() { "dark" } else { "light" }
    }

    fn current(&self) -> &'static str {
        self.root
            .get_attribute("data-theme")
            .and_then(|t| parse(&t))
            .unwrap_or_else(|| self.device())
    }

    fn apply(&self, theme: &'static str) {
        let storage = self.storage();
        if theme == self.device() {
            let _ = self.root.remove_attribute("data-theme");
            storage.map(|s| s.remove_item(KEY));
        } else {
            let _ = self.root.set_attribute("data-theme", theme);
            storage.map(|s| s.set_item(KEY, theme));
        }
    }

    fn label(&self, button: &HtmlElement) {
        let dark = self.current() == "dark";
        let _ = button.set_attribute("aria-pressed", if dark { "true" } else { "false" });
        let (label, title) = if dark {
            ("Switch to light mode", "Light mode")
        } else {
            ("Switch to dark mode", "Dark mode")
        };
        let _ = button.set_attribute("aria-label", label);
        button.set_title(title);
    }

    /// Grows the new theme out from the button, where the browser has View
    /// Transitions and the visitor allows motion.
    fn toggle(self: &Rc<Self>, button: &HtmlElement) {
        let next = if self.current() == "dark" { "light" } else { "dark" };
        let start = Reflect::get(&self.document, &"startViewTransition".into())
            .ok()
            .and_then(|f| f.dyn_into::<Function>().ok());
        let reduced = self
            .window
            .match_media("(prefers-reduced-motion: reduce)")
            .ok()
            .flatten()
            .is_some_and(|m| m.matches());
        let Some(start) = start.filter(|_| !reduced) else {
            self.apply(next);
            self.label(button);
            return;
        };
        let size = |v: Result<JsValue, JsValue>| v.ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
        let (width, height) = (size(self.window.inner_width()), size(self.window.inner_height()));
        let rect = button.get_bounding_client_rect();
        let x = rect.left() + rect.width() / 2.0;
        let y = rect.top() + rect.height() / 2.0;
        let reach = x.max(width - x).hypot(y.max(height - y));
        let _ = self.root.class_list().add_1("switching");
        let update = {
            let (theme, button) = (self.clone(), button.clone());
            Closure::once_into_js(move || {
                theme.apply(next);
                theme.label(&button);
            })
        };
        let Ok(change) = start.call1(&self.document, &update) else {
            let _ = self.root.class_list().remove_1("switching");
            return;
        };
        let promise = |name: &str| Reflect::get(&change, &name.into()).ok()?.dyn_into::<Promise>().ok();
        if let Some(finished) = promise("finished") {
            let root = self.root.clone();
            spawn_local(async move {
                let _ = JsFuture::from(finished).await;
                let _ = root.class_list().remove_1("switching");
            });
        }
        if let Some(ready) = promise("ready") {
            let root = self.root.clone();
            spawn_local(async move {
                if JsFuture::from(ready).await.is_ok() {
                    grow(&root, x, y, reach);
                }
            });
        }
    }
}

fn grow(root: &Element, x: f64, y: f64, reach: f64) {
    let set = |o: &Object, k: &str, v: JsValue| {
        let _ = Reflect::set(o, &k.into(), &v);
    };
    let frames = Object::new();
    let path = Array::of2(
        &format!("circle(0px at {x}px {y}px)").into(),
        &format!("circle({reach}px at {x}px {y}px)").into(),
    );
    set(&frames, "clipPath", path.into());
    let options = Object::new();
    set(&options, "duration", 700.into());
    set(&options, "easing", "cubic-bezier(0.65, 0, 0.35, 1)".into());
    set(&options, "pseudoElement", "::view-transition-new(root)".into());
    if let Some(animate) = Reflect::get(root, &"animate".into())
        .ok()
        .and_then(|f| f.dyn_into::<Function>().ok())
    {
        let _ = animate.call2(root, &frames, &options);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_light_and_dark_are_themes() {
        assert_eq!(parse("dark"), Some("dark"));
        assert_eq!(parse("light"), Some("light"));
        assert_eq!(parse("Dark"), None);
        assert_eq!(parse(""), None);
    }
}
