//! What api.rustyard.store answers: the search API and the read-only remote
//! MCP server.
//!
//! Everything here is plain Rust over `rustyard_core`: the Worker in
//! `worker/` only fetches `index.json`, reads the request and writes the
//! response. Search, records and ranking are the same code the CLI, the app
//! and the site generator use, so they cannot drift apart. Requests, queries
//! and bodies are never logged.

pub mod data;
pub mod mcp;

pub use rustyard_core;

use percent_encoding::percent_decode_str;
use rustyard_core::api;
use rustyard_core::platform::Os;
use rustyard_core::registry::{Index, normalize};
use rustyard_core::search;
use serde::Serialize;
use serde_json::{Value, json};
use url::Url;

pub const SITE: &str = "https://rustyard.store";
pub const DOCS: &str = "https://rustyard.store/agents/";
pub const OPENAPI: &str = "https://rustyard.store/api/v1/openapi.json";

/// Queries, categories and program names, in characters.
pub const MAX_QUERY: usize = 200;
pub const DEFAULT_LIMIT: usize = 20;
pub const MAX_LIMIT: usize = 100;
/// MCP request bodies. One tool call fits in a few hundred bytes.
pub const MAX_BODY: usize = 64 * 1024;
/// Requests a minute per client, enforced by the Workers rate limiter.
pub const RATE_LIMIT: u32 = 60;

const CORS: [(&str, &str); 5] = [
    ("access-control-allow-origin", "*"),
    ("access-control-allow-methods", "GET, HEAD, POST, OPTIONS"),
    (
        "access-control-allow-headers",
        "Content-Type, Accept, Authorization, Mcp-Session-Id, Mcp-Protocol-Version, Last-Event-ID",
    ),
    (
        "access-control-expose-headers",
        "Mcp-Session-Id, Mcp-Protocol-Version, Retry-After",
    ),
    ("access-control-max-age", "86400"),
];

/// Responses from registry data may be cached for a few minutes.
const CACHE: &str = "public, max-age=300";

/// What the Worker read from the request.
pub struct Request<'a> {
    pub method: &'a str,
    pub url: &'a str,
    /// The body of a POST; `None` when it was larger than [`MAX_BODY`].
    pub body: Option<&'a [u8]>,
    /// The `Mcp-Protocol-Version` header.
    pub protocol_version: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn empty(status: u16) -> Response {
        Response {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub fn json(status: u16, value: &impl Serialize) -> Response {
        let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
        Response::empty(status)
            .header("content-type", "application/json; charset=utf-8")
            .with_body(body)
    }

    fn with_body(mut self, body: Vec<u8>) -> Response {
        self.body = body;
        self
    }

    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Response {
        self.headers.retain(|(n, _)| *n != name);
        self.headers.push((name, value.into()));
        self
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str())
    }

    /// The body as JSON (tests and callers that inspect answers).
    pub fn value(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// A JSON error the caller can read: `{"error": "..."}`, never cached.
pub fn error(status: u16, message: &str) -> Response {
    Response::json(status, &json!({ "error": message })).header("cache-control", "no-store")
}

/// The answer once a client used up its requests for the minute.
pub fn too_many_requests() -> Response {
    with_cors(
        error(
            429,
            &format!("Too many requests: the limit is {RATE_LIMIT} a minute. Try again shortly."),
        )
        .header("retry-after", "60"),
    )
}

fn unavailable() -> Response {
    error(503, "Registry data is not available right now. Try again in a minute.").header("retry-after", "60")
}

fn with_cors(mut res: Response) -> Response {
    for (name, value) in CORS {
        res = res.header(name, value);
    }
    res.header("x-content-type-options", "nosniff")
}

/// Who the rate limit counts against: the IPv4 address, or the /64 of an
/// IPv6 address, since one IPv6 user usually holds a whole /64.
pub fn limit_key(ip: Option<&str>) -> String {
    let Some(ip) = ip else { return "unknown".into() };
    match ip.parse::<std::net::Ipv6Addr>() {
        Ok(v6) if v6.to_ipv4_mapped().is_none() => {
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
        Ok(v6) => v6.to_ipv4_mapped().map(|v4| v4.to_string()).unwrap_or_default(),
        Err(_) => ip.to_string(),
    }
}

/// Answer one request. `data` is the registry index, or `None` while there
/// is no good copy.
pub fn handle(req: &Request, data: Option<&Index>) -> Response {
    if req.method == "OPTIONS" {
        return with_cors(Response::empty(204));
    }
    let mut res = route(req, data).unwrap_or_else(|e| e);
    if req.method == "HEAD" {
        res.body.clear();
    }
    with_cors(res)
}

fn route(req: &Request, data: Option<&Index>) -> Result<Response, Response> {
    let url = Url::parse(req.url).map_err(|_| error(400, "Bad request URL."))?;
    let trimmed = url.path().trim_end_matches('/');
    let path = if trimmed.is_empty() { "/" } else { trimmed };
    let data = || data.ok_or_else(unavailable);

    if path == "/mcp" {
        if req.method == "POST" {
            return Ok(mcp::handle(req.body, req.protocol_version, data().ok()));
        }
        // Stateless server: no SSE stream to open and no session to end.
        return Err(error(405, "Use POST for MCP requests.").header("allow", "POST, OPTIONS"));
    }
    if !matches!(req.method, "GET" | "HEAD") {
        return Err(error(405, "Only GET is supported here.").header("allow", "GET, HEAD, OPTIONS"));
    }

    if path == "/" {
        let origin = url.origin().ascii_serialization();
        let about = json!({
            "name": "Rustyard registry API",
            "docs": DOCS,
            "openapi": OPENAPI,
            "mcp": format!("{origin}/mcp"),
            "endpoints": ["/v1/search?q=", "/v1/apps/{id}", "/v1/alternatives/{program}"],
        });
        return Ok(Response::json(200, &about).header("cache-control", CACHE));
    }
    if path == "/openapi.json" {
        return Ok(Response::empty(302).header("location", OPENAPI));
    }

    if path == "/v1/search" {
        let param = |name: &str| url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned());
        let Some(query) = param("q") else {
            return Err(error(
                400,
                "q is required: a program to replace, an app name or keywords.",
            ));
        };
        let bad = |e: String| error(400, &e);
        let os = parse_os(param("os").as_deref()).map_err(bad)?;
        let limit = parse_limit(param("limit").as_deref()).map_err(bad)?;
        let category = param("category");
        let params = SearchParams {
            query: &query,
            os,
            category: category.as_deref(),
            limit,
        };
        let found = search_apps(data()?, &params).map_err(bad)?;
        return Ok(Response::json(200, &found).header("cache-control", CACHE));
    }

    if let Some(id) = segment(path, "/v1/apps/") {
        let index = data()?;
        return match id.and_then(|id| get_app(index, &id)) {
            Some(app) => Ok(Response::json(200, &app).header("cache-control", CACHE)),
            None => Err(error(404, "No application with this id. Search with /v1/search?q=.")),
        };
    }

    if let Some(program) = segment(path, "/v1/alternatives/") {
        let index = data()?;
        let found = match program {
            Some(p) => find_alternatives(index, &p).map_err(|e| error(400, &e))?,
            None => None,
        };
        return match found {
            Some(inc) => Ok(Response::json(200, &inc).header("cache-control", CACHE)),
            None => Err(error(
                404,
                "Rustyard does not know this program. Search with /v1/search?q=.",
            )),
        };
    }

    Err(error(404, &format!("Not found. See {DOCS}")))
}

/// The one path segment after `prefix`, percent-decoded. `Some(None)` when
/// it is not valid UTF-8; `None` when `path` is not under `prefix`.
fn segment(path: &str, prefix: &str) -> Option<Option<String>> {
    let rest = path.strip_prefix(prefix)?;
    if rest.is_empty() || rest.contains('/') {
        return None;
    }
    Some(percent_decode_str(rest).decode_utf8().ok().map(|s| s.into_owned()))
}

pub fn parse_os(os: Option<&str>) -> Result<Option<Os>, String> {
    match os {
        None | Some("") => Ok(None),
        Some(s) => serde_json::from_value(json!(s))
            .map(Some)
            .map_err(|_| "os must be one of windows, macos, linux".to_string()),
    }
}

/// A `limit` query parameter: a whole number from 1 to [`MAX_LIMIT`].
pub fn parse_limit(limit: Option<&str>) -> Result<usize, String> {
    match limit {
        None | Some("") => Ok(DEFAULT_LIMIT),
        Some(s) => s
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=MAX_LIMIT).contains(n) && s.bytes().all(|b| b.is_ascii_digit()))
            .ok_or_else(limit_error),
    }
}

fn limit_error() -> String {
    format!("limit must be a whole number from 1 to {MAX_LIMIT}")
}

/// Refuses text longer than [`MAX_QUERY`] characters.
pub fn capped<'a>(value: &'a str, what: &str) -> Result<&'a str, String> {
    if value.chars().count() > MAX_QUERY {
        return Err(format!("{what} is longer than {MAX_QUERY} characters"));
    }
    Ok(value)
}

pub struct SearchParams<'a> {
    pub query: &'a str,
    pub os: Option<Os>,
    pub category: Option<&'a str>,
    pub limit: usize,
}

/// The same ranking as `rustyard search`, as public records.
pub fn search_apps(index: &Index, p: &SearchParams) -> Result<Value, String> {
    capped(p.query, "the query")?;
    let category = match p.category {
        Some(c) if !c.is_empty() => Some(normalize(capped(c, "the category")?)),
        _ => None,
    };
    let items: Vec<api::SearchResult> = search::search(index, p.query, p.os)
        .iter()
        .filter(|hit| {
            category
                .as_ref()
                .is_none_or(|c| normalize(hit.app.manifest.category.as_deref().unwrap_or_default()) == *c)
        })
        .take(p.limit)
        .map(|hit| api::search_result(index, hit))
        .collect();
    Ok(json!({
        "schema": api::SCHEMA,
        "generated_at": index.generated_at,
        "query": p.query,
        "items": items,
    }))
}

/// One app with its files, by its Rustyard id.
pub fn get_app(index: &Index, id: &str) -> Option<api::AppDetail> {
    index.app(id).map(|app| api::detail(index, app))
}

/// The program and its alternatives, by its id, name or one of its aliases.
pub fn find_alternatives(index: &Index, program: &str) -> Result<Option<api::IncumbentRecord>, String> {
    capped(program, "the program name")?;
    Ok(index.incumbent(program).map(|inc| api::incumbent(index, inc)))
}

pub fn list_categories(index: &Index) -> api::List<api::Category> {
    api::List::new(index, api::categories(index))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rustyard_core::registry::BUNDLED;
    use std::sync::OnceLock;

    pub fn index() -> &'static Index {
        static INDEX: OnceLock<Index> = OnceLock::new();
        INDEX.get_or_init(|| Index::parse(BUNDLED.as_bytes()).unwrap())
    }

    pub fn get(url: &str) -> Response {
        call("GET", url, None)
    }

    pub fn call(method: &str, url: &str, body: Option<&[u8]>) -> Response {
        let full = format!("https://api.rustyard.store{url}");
        handle(
            &Request {
                method,
                url: &full,
                body,
                protocol_version: None,
            },
            Some(index()),
        )
    }

    fn ids(res: &Response) -> Vec<String> {
        res.value()["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn search_finds_what_replaces_a_program_in_cli_order() {
        let res = get("/v1/search?q=grep");
        assert_eq!(res.status, 200);
        assert_eq!(res.get("cache-control"), Some(CACHE));
        let v = res.value();
        assert_eq!(v["schema"], 1);
        assert_eq!(v["query"], "grep");
        assert_eq!(v["items"][0]["id"], "ripgrep");
        assert_eq!(v["items"][0]["alternative_to"]["name"], "grep");
        let cli: Vec<String> = search::search(index(), "grep", None)
            .iter()
            .take(DEFAULT_LIMIT)
            .map(|h| h.app.id().to_string())
            .collect();
        assert_eq!(ids(&res), cli);
    }

    #[test]
    fn search_applies_limit_category_and_os() {
        assert_eq!(ids(&get("/v1/search?q=terminal&limit=2")).len(), 2);
        let terminal = get("/v1/search?q=editor&category=Terminal&limit=100").value();
        for item in terminal["items"].as_array().unwrap() {
            assert_eq!(item["category"], "terminal");
        }
        let mac: Vec<String> = search::search(index(), "editor", Some(Os::Macos))
            .iter()
            .take(5)
            .map(|h| h.app.id().to_string())
            .collect();
        assert_eq!(ids(&get("/v1/search?q=editor&os=macos&limit=5")), mac);
        assert!(ids(&get("/v1/search?q=zzzzqqqqxxxx")).is_empty());
    }

    #[test]
    fn bad_parameters_get_a_json_400() {
        for url in [
            "/v1/search",
            "/v1/search?q=x&limit=0",
            "/v1/search?q=x&limit=101",
            "/v1/search?q=x&limit=2.5",
            "/v1/search?q=x&limit=-1",
            "/v1/search?q=x&os=beos",
        ] {
            let res = get(url);
            assert_eq!(res.status, 400, "{url}");
            assert!(res.value()["error"].is_string(), "{url}");
            assert_eq!(res.get("cache-control"), Some("no-store"));
        }
        let long = "a".repeat(MAX_QUERY + 1);
        assert_eq!(get(&format!("/v1/search?q={long}")).status, 400);
        assert_eq!(get(&format!("/v1/search?q=x&category={long}")).status, 400);
        assert_eq!(get(&format!("/v1/alternatives/{long}")).status, 400);
    }

    #[test]
    fn apps_and_alternatives() {
        let app = get("/v1/apps/ripgrep");
        assert_eq!(app.status, 200);
        let v = app.value();
        assert_eq!(v["id"], "ripgrep");
        assert!(v["files"].as_array().is_some_and(|f| !f.is_empty()));
        assert_eq!(get("/v1/apps/does-not-exist").status, 404);
        assert_eq!(get("/v1/apps/%FF").status, 404);
        assert_eq!(get("/v1/apps/a/b").status, 404);

        for name in ["grep", "GREP", "Visual%20Studio%20Code", "vscode"] {
            let res = get(&format!("/v1/alternatives/{name}"));
            assert_eq!(res.status, 200, "{name}");
            assert!(res.value()["alternatives"].as_array().is_some_and(|a| !a.is_empty()));
        }
        assert_eq!(get("/v1/alternatives/not-a-known-program").status, 404);
    }

    #[test]
    fn http_basics() {
        let pre = call("OPTIONS", "/v1/search", None);
        assert_eq!(pre.status, 204);
        assert_eq!(pre.get("access-control-allow-origin"), Some("*"));

        let root = get("/");
        assert_eq!(root.value()["mcp"], "https://api.rustyard.store/mcp");
        assert_eq!(get("/openapi.json").get("location"), Some(OPENAPI));

        let missing = get("/nope");
        assert_eq!(missing.status, 404);
        assert!(missing.value()["error"].as_str().unwrap().contains(DOCS));
        assert_eq!(missing.get("x-content-type-options"), Some("nosniff"));

        let post = call("POST", "/v1/search?q=x", Some(b"{}"));
        assert_eq!(post.status, 405);
        assert_eq!(post.get("allow"), Some("GET, HEAD, OPTIONS"));
        assert_eq!(get("/mcp").status, 405);
        assert_eq!(call("DELETE", "/mcp", None).status, 405);

        let head = call("HEAD", "/v1/search?q=grep", None);
        assert_eq!(head.status, 200);
        assert!(head.body.is_empty());
        assert!(head.get("content-type").is_some());
    }

    #[test]
    fn no_data_is_a_503_with_retry_after() {
        let req = Request {
            method: "GET",
            url: "https://api.rustyard.store/v1/search?q=grep",
            body: None,
            protocol_version: None,
        };
        let res = handle(&req, None);
        assert_eq!(res.status, 503);
        assert_eq!(res.get("retry-after"), Some("60"));
        // The root and the docs pointer need no data.
        let root = Request {
            url: "https://api.rustyard.store/",
            ..req
        };
        assert_eq!(handle(&root, None).status, 200);
    }

    #[test]
    fn rate_limit_key_is_the_ipv4_or_the_ipv6_64() {
        assert_eq!(limit_key(Some("203.0.113.9")), "203.0.113.9");
        assert_eq!(limit_key(Some("2001:db8:1:2:3:4:5:6")), "2001:db8:1:2::/64");
        assert_eq!(limit_key(Some("2001:0DB8:0001:0002::1")), "2001:db8:1:2::/64");
        assert_eq!(limit_key(Some("2001:db8::1")), "2001:db8:0:0::/64");
        assert_eq!(limit_key(Some("::ffff:203.0.113.9")), "203.0.113.9");
        assert_eq!(limit_key(None), "unknown");
        let limited = too_many_requests();
        assert_eq!(limited.status, 429);
        assert_eq!(limited.get("retry-after"), Some("60"));
        assert_eq!(limited.get("access-control-allow-origin"), Some("*"));
    }
}
