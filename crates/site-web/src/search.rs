//! The front page's search. The page carries the registry cut down to what
//! search reads; the browser runs the same [`search::search`] as
//! `rustyard search`, so both rank alike.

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

#[cfg(test)]
mod tests {
    use super::*;
    use rustyard_core::{features, registry};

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

    const FEATURES: &str = include_str!("../../../registry/features.toml");

    /// The bundled index with every feature and the claims of a few
    /// editors and terminals.
    fn with_claims() -> Index {
        let mut index = Index::parse(registry::bundled().as_bytes()).unwrap();
        index.features = features::parse_features(FEATURES, &index.incumbents).unwrap();
        for (id, text) in [
            ("zed", include_str!("../../../registry/claims/zed.toml")),
            ("helix", include_str!("../../../registry/claims/helix.toml")),
            ("alacritty", include_str!("../../../registry/claims/alacritty.toml")),
        ] {
            let app = index.apps.iter_mut().find(|a| a.id() == id).unwrap();
            app.meta.features = features::parse_claims(text, &app.manifest, &index.features).unwrap();
        }
        index
    }

    /// The claims as the front page carries them: no quote, note or
    /// evidence.
    fn cut_down(index: &Index) -> String {
        let mut data = serde_json::to_value(index).unwrap();
        for app in data["apps"].as_array_mut().unwrap() {
            let claims = app["meta"].get_mut("features").and_then(Value::as_array_mut);
            for claim in claims.into_iter().flatten() {
                let claim = claim.as_object_mut().unwrap();
                claim.retain(|k, _| ["feature", "state", "source", "os"].contains(&k.as_str()));
                claim.insert("evidence".into(), json!(""));
            }
        }
        data.to_string()
    }

    #[test]
    fn feature_words_rank_like_the_cli_search() {
        let index = with_claims();
        let site = Search::new(&cut_down(&index)).unwrap();
        assert_eq!(site.index.features.len(), index.features.len());
        assert_eq!(
            site.index.app("zed").unwrap().meta.features.len(),
            index.app("zed").unwrap().meta.features.len()
        );
        for q in [
            "editor with vi mode",
            "vi mode",
            "terminal with gpu rendering",
            "editor without telemetry",
        ] {
            let hits: Vec<Value> = serde_json::from_str(&site.run(q, "linux")).unwrap();
            let want = search::search(&index, q, Some(Os::Linux));
            let ids = |hits: &[Value]| -> Vec<(String, i64)> {
                hits.iter()
                    .map(|h| (h["id"].as_str().unwrap().to_owned(), h["score"].as_i64().unwrap()))
                    .collect()
            };
            let want: Vec<(String, i64)> = want.iter().map(|h| (h.app.id().to_owned(), h.score)).collect();
            assert_eq!(ids(&hits), want, "{q}");
        }
        let zed = |search: &Search| {
            let hits: Vec<Value> = serde_json::from_str(&search.run("editor with vi mode", "linux")).unwrap();
            hits.iter().position(|h| h["id"] == "zed")
        };
        assert_eq!(zed(&site), Some(0), "its claim ranks zed first");
        assert_ne!(zed(&bundled()), Some(0));
    }

    #[test]
    fn an_unknown_system_ranks_for_none() {
        assert_eq!(parse_os("macos"), Some(Os::Macos));
        assert_eq!(parse_os(""), None);
        assert_eq!(parse_os("MacOS"), None);
        assert_eq!(bundled().run("zed", "beos"), bundled().run("zed", ""));
    }
}
