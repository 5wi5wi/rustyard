//! The search on the front page of rustyard.store. The page carries the
//! registry cut down to what search reads; the browser runs the same
//! [`search::search`] as `rustyard search`, so both rank alike.

use rustyard_core::platform::Os;
use rustyard_core::registry::Index;
use rustyard_core::search::{self, Hit};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

/// The registry the front page carries, ready to search.
#[wasm_bindgen]
pub struct Search {
    index: Index,
}

#[wasm_bindgen]
impl Search {
    /// Reads the page's search data (`search_data` in rustyard-site).
    #[wasm_bindgen(constructor)]
    pub fn new(data: &str) -> Result<Search, JsError> {
        Ok(Search::from_index(serde_json::from_str(data)?))
    }

    /// Apps for `query`, best first, as JSON:
    /// `[{"id", "category", "score", "replaces": {"name", "relation"} | null}]`.
    /// `os` is `windows`, `macos` or `linux`; anything else ranks for no system.
    pub fn run(&self, query: &str, os: &str) -> String {
        let hits: Vec<Value> = self
            .hits(query, parse_os(os))
            .into_iter()
            .map(|h| {
                json!({
                    "id": h.app.id(),
                    "category": h.app.manifest.category,
                    "score": h.score,
                    "replaces": h.replaces.map(|(name, relation)| json!({ "name": name, "relation": relation })),
                })
            })
            .collect();
        Value::Array(hits).to_string()
    }
}

impl Search {
    pub fn from_index(index: Index) -> Search {
        Search { index }
    }

    pub fn hits(&self, query: &str, os: Option<Os>) -> Vec<Hit<'_>> {
        search::search(&self.index, query, os)
    }
}

pub fn parse_os(os: &str) -> Option<Os> {
    serde_json::from_value(Value::String(os.to_owned())).ok()
}
pub use rustyard_core;

#[cfg(test)]
mod tests {
    use super::*;
    use rustyard_core::registry;

    fn bundled() -> Search {
        Search::from_index(Index::parse(registry::bundled().as_bytes()).unwrap())
    }

    #[test]
    fn answers_like_the_cli_search() {
        let index = Index::parse(registry::bundled().as_bytes()).unwrap();
        let hits: Vec<Value> = serde_json::from_str(&bundled().run("grep", "linux")).unwrap();
        let want = search::search(&index, "grep", Some(Os::Linux));
        assert_eq!(hits.len(), want.len());
        assert_eq!(hits[0]["id"], "ripgrep");
        assert_eq!(hits[0]["score"], want[0].score);
        assert_eq!(hits[0]["replaces"], json!({ "name": "grep", "relation": "direct" }));
        assert_eq!(hits[0]["category"], json!(want[0].app.manifest.category));
    }

    #[test]
    fn an_unknown_system_ranks_for_none() {
        assert_eq!(parse_os("macos"), Some(Os::Macos));
        assert_eq!(parse_os(""), None);
        assert_eq!(parse_os("MacOS"), None);
        assert_eq!(bundled().run("zed", "beos"), bundled().run("zed", ""));
    }
}
