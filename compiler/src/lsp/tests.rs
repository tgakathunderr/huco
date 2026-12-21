//! The language server, driven as an editor would drive it.

use super::*;

fn frame(message: &Json) -> String {
    let body = message.to_string();
    format!("Content-Length: {}\r\n\r\n{body}", body.len())
}

/// Sends the messages; gives every message the server wrote back.
fn session(messages: &[Json]) -> Vec<Json> {
    let input: String = messages.iter().map(frame).collect();
    let mut output = Vec::new();
    serve(input.as_bytes(), &mut output).expect("serves");
    let mut replies = Vec::new();
    let mut rest = output.as_slice();
    while let Ok(Some(message)) = read_message(&mut rest) {
        replies.push(message);
    }
    replies
}

const URI: &str = "untitled:test.huco";

fn open(text: &str) -> Json {
    json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": { "uri": URI, "text": text } } })
}

fn request(id: i64, method: &str, line: u64, character: u64) -> Json {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": { "textDocument": { "uri": URI }, "position": { "line": line, "character": character } } })
}

#[test]
fn reports_problems_with_their_ranges() {
    let replies = session(&[open("set x to 1\nsay x + \"a\"\n"), json!({ "jsonrpc": "2.0", "method": "exit" })]);
    let diagnostics = &replies[0]["params"]["diagnostics"];
    assert_eq!(diagnostics.as_array().map(Vec::len), Some(1), "{replies:?}");
    assert_eq!(diagnostics[0]["range"]["start"]["line"], 1);
    assert_eq!(diagnostics[0]["severity"], 1);
}

#[test]
fn hover_completion_definition_and_formatting() {
    let text = "to find double of n (Integer), giving Integer:\n    return n * 2\nset  total to double of 4\n";
    let replies = session(&[
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
        open(text),
        request(2, "textDocument/hover", 2, 16),
        request(3, "textDocument/completion", 0, 0),
        request(4, "textDocument/definition", 2, 16),
        request(5, "textDocument/formatting", 0, 0),
        request(6, "textDocument/unknownThing", 0, 0),
        json!({ "jsonrpc": "2.0", "id": 7, "method": "shutdown" }),
        json!({ "jsonrpc": "2.0", "method": "exit" }),
    ]);
    let by_id = |id: i64| replies.iter().find(|r| r["id"] == id).cloned().unwrap_or(Json::Null);
    assert_eq!(by_id(1)["result"]["capabilities"]["hoverProvider"], true);
    let hover = by_id(2)["result"]["contents"]["value"].as_str().unwrap_or("").to_string();
    assert!(hover.contains("double of") && hover.contains("Integer"), "{hover}");
    let labels: Vec<String> = by_id(3)["result"].as_array().into_iter().flatten().filter_map(|i| i["label"].as_str().map(String::from)).collect();
    assert!(labels.contains(&"double of …".to_string()) && labels.contains(&"set".to_string()) && labels.contains(&"total".to_string()), "{labels:?}");
    assert_eq!(by_id(4)["result"]["range"]["start"]["line"], 0);
    assert_eq!(by_id(4)["result"]["uri"], URI);
    assert_eq!(by_id(5)["result"][0]["newText"], "to find double of n (Integer), giving Integer:\n    return n * 2\nset total to double of 4\n");
    assert_eq!(by_id(6)["error"]["code"], -32601);
    assert!(by_id(7).get("result").is_some());
}

#[test]
fn file_uris_become_paths_and_back() {
    let path = analysis::path_of("file:///c%3A/Users/a%20b/x.huco").expect("a path");
    assert_eq!(path, std::path::PathBuf::from("c:/Users/a b/x.huco"));
    assert_eq!(analysis::uri_of(&path).as_deref(), Some("file:///c:/Users/a%20b/x.huco"));
    assert_eq!(analysis::path_of("file:///home/x.huco"), Some(std::path::PathBuf::from("/home/x.huco")));
}

#[test]
fn a_message_without_a_length_is_skipped() {
    let input = format!("Bogus: 1\r\n\r\n{}", frame(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })));
    let mut output = Vec::new();
    serve(input.as_bytes(), &mut output).expect("serves");
    assert!(String::from_utf8_lossy(&output).contains("hoverProvider"));
    assert_eq!(analysis::path_of("file://otherhost/x.huco"), None);
    assert_eq!(analysis::path_of("file://localhost/home/x.huco"), Some(std::path::PathBuf::from("/home/x.huco")));
}
