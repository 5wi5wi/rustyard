//! A config.toml that could not be read is told to the agent once: in the
//! first tool answer of a session, as an item of its own, not in every answer
//! after it.

use super::*;
use rustyard_core::paths::Paths;

struct Home(std::path::PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn home(name: &str) -> (Home, Paths) {
    let dir = std::env::temp_dir().join(format!("rustyard-mcp-notice-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let paths = Paths::under(dir.clone());
    std::fs::create_dir_all(paths.config_file.parent().unwrap()).unwrap();
    std::fs::write(&paths.config_file, "theme = 42\n").unwrap();
    (Home(dir), paths)
}

fn call(id: u64, name: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": {} } })
}

fn text(answer: &Value) -> String {
    answer["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn an_unreadable_config_fills_the_notice() {
    let (_home, paths) = home("ctx");
    let ctx = Ctx::with_paths(paths).unwrap();
    let notice = ctx.notice.expect("an unreadable config.toml must leave a notice");
    assert!(notice.contains(".bad"), "notice: {notice}");
}

#[test]
fn the_first_answer_carries_the_notice_and_later_ones_do_not() {
    let (_home, paths) = home("session");
    let ctx = Ctx::with_paths(paths).unwrap();
    let input = [
        json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } } }),
        call(1, "list_installed"),
        call(2, "list_installed"),
    ];
    let text_in: String = input.iter().map(|v| format!("{v}\n")).collect();
    let mut out = Vec::new();
    let mut server = Server::new(ctx, std::io::Cursor::new(text_in), &mut out);
    server.offline = true;
    server.run().unwrap();
    let out: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(out.len(), 3, "{out:?}");

    // Clients that only read the text still get the data as JSON.
    let first = &out[1]["result"];
    let data: Value = serde_json::from_str(&text(&out[1]))
        .unwrap_or_else(|e| panic!("the first answer's text must be JSON ({e}): {}", text(&out[1])));
    assert_eq!(data, first["structuredContent"]);
    let second = &out[2]["result"];
    assert_eq!(text(&out[1]), text(&out[2]), "the notice must not change the answer");

    let items = first["content"].as_array().unwrap();
    assert_eq!(items.len(), 2, "the answer, then the notice: {items:?}");
    assert_eq!(items[1]["type"], "text");
    let notice = items[1]["text"].as_str().unwrap_or_default();
    assert!(notice.contains(".bad"), "notice: {notice}");
    assert!(notice.contains("could not be read"), "notice: {notice}");

    let items = second["content"].as_array().unwrap();
    assert_eq!(items.len(), 1, "the notice is told once: {items:?}");
}
