use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{Element, Event, EventTarget, NodeList};

/// The elements of a `querySelectorAll`, as `T`; none when the selector failed.
pub fn elements<T: JsCast>(list: Result<NodeList, JsValue>) -> Vec<T> {
    let Ok(list) = list else {
        return Vec::new();
    };
    (0..list.length())
        .filter_map(|i| list.item(i)?.dyn_into().ok())
        .collect()
}

pub fn first<T: JsCast>(found: Result<Option<Element>, JsValue>) -> Option<T> {
    found.ok().flatten()?.dyn_into().ok()
}

/// `el.dataset[key]` for the lowercase keys the pages use.
pub fn data(el: &Element, key: &str) -> Option<String> {
    el.get_attribute(&format!("data-{key}"))
}

/// Listens for the page's lifetime.
pub fn on(target: &EventTarget, event: &str, f: impl FnMut(Event) + 'static) {
    let f = Closure::<dyn FnMut(Event)>::new(f);
    let _ = target.add_event_listener_with_callback(event, f.as_ref().unchecked_ref());
    f.forget();
}

/// `Math.round`: halves round up, toward +∞, where Rust rounds them away from zero.
pub fn js_round(x: f64) -> f64 {
    if x < 0.0 && x - x.trunc() == -0.5 {
        x.trunc()
    } else {
        x.round()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_like_math_round() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(-2.6), -3.0);
        assert_eq!(js_round(-0.4), 0.0);
        assert!(js_round(-0.4).is_sign_negative());
        assert!(js_round(-0.5).is_sign_negative());
        assert_eq!(js_round(-30.0 / 30.4), -1.0);
    }
}
