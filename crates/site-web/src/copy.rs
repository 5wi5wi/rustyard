//! The copy button on each terminal command. It is made here, so a page
//! without its script, or a browser without a clipboard, shows none.

use std::cell::Cell;
use std::rc::Rc;

use js_sys::Reflect;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Clipboard, Document, Element, Window};

use crate::dom::{elements, first, on};

const COPIED_FOR_MS: i32 = 2000;

pub fn start(window: &Window, document: &Document) {
    let Some(clipboard) = clipboard(window) else {
        return;
    };
    for block in elements::<Element>(document.query_selector_all(".cmd")) {
        add_button(window, document, &clipboard, &block);
    }
}

/// Browsers leave the clipboard out on pages not served over HTTPS.
fn clipboard(window: &Window) -> Option<Clipboard> {
    Reflect::get(&window.navigator(), &"clipboard".into())
        .ok()?
        .dyn_into()
        .ok()
}

/// The button's look and name, and what is read out when it changes.
struct Label {
    button: Element,
    said: Element,
}

impl Label {
    fn show(&self, copied: bool) {
        let (text, name, said) = words(copied);
        self.button.set_text_content(Some(text));
        let _ = self.button.set_attribute("aria-label", name);
        let _ = self.button.class_list().toggle_with_force("done", copied);
        self.said.set_text_content(Some(said));
    }
}

fn words(copied: bool) -> (&'static str, &'static str, &'static str) {
    if copied {
        ("Copied", "Copied", "Copied")
    } else {
        ("Copy", "Copy command", "")
    }
}

fn add_button(window: &Window, document: &Document, clipboard: &Clipboard, block: &Element) {
    let Some(code) = first::<Element>(block.query_selector("code")) else {
        return;
    };
    let (Ok(button), Ok(said)) = (document.create_element("button"), document.create_element("span")) else {
        return;
    };
    button.set_class_name("copy");
    let _ = button.set_attribute("type", "button");
    said.set_class_name("sr");
    let _ = said.set_attribute("role", "status");
    let _ = block.append_with_node_2(&button, &said);
    let label = Rc::new(Label {
        button: button.clone(),
        said,
    });
    label.show(false);

    let revert: js_sys::Function = {
        let label = label.clone();
        Closure::<dyn FnMut()>::new(move || label.show(false))
            .into_js_value()
            .unchecked_into()
    };
    let timer = Rc::new(Cell::new(0));
    let (window, clipboard) = (window.clone(), clipboard.clone());
    on(&button, "click", move |_| {
        let writing = clipboard.write_text(&code.text_content().unwrap_or_default());
        let (window, label, revert, timer) = (window.clone(), label.clone(), revert.clone(), timer.clone());
        spawn_local(async move {
            if JsFuture::from(writing).await.is_err() {
                return;
            }
            label.show(true);
            window.clear_timeout_with_handle(timer.get());
            let waiting = window.set_timeout_with_callback_and_timeout_and_arguments_0(&revert, COPIED_FOR_MS);
            timer.set(waiting.unwrap_or(0));
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_is_said_only_once_the_command_is_copied() {
        assert_eq!(words(false), ("Copy", "Copy command", ""));
        assert_eq!(words(true), ("Copied", "Copied", "Copied"));
    }
}
