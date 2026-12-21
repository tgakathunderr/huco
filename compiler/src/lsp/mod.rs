//! `huco lsp`: a language server for editors (the Language Server Protocol,
//! JSON-RPC over standard input and output).
//!
//! It reports problems as you type, shows types on hover, completes words and
//! phrases, goes to where a phrase or type is defined, and formats documents.
//! The work is in `analysis`; this file reads and writes messages.

mod analysis;

use std::collections::HashMap;
use std::io::{BufRead, Read, Write};

const MAX_HEADER_LINE: u64 = 8 * 1024;
const MAX_MESSAGE: usize = 64 * 1024 * 1024;

use serde_json::{json, Value as Json};

use analysis::Document;

/// Serves one editor until it says `exit` or closes the connection.
pub fn serve(input: impl BufRead, output: impl Write) -> std::io::Result<()> {
    let mut server = Server { docs: HashMap::new(), out: output, shutdown: false };
    let mut input = input;
    while let Some(message) = read_message(&mut input)? {
        if !server.handle(&message)? {
            break;
        }
    }
    Ok(())
}

struct Server<W: Write> {
    docs: HashMap<String, Document>,
    out: W,
    shutdown: bool,
}

/// Reads one message: `Content-Length` headers, a blank line, then JSON.
fn read_message(input: &mut impl BufRead) -> std::io::Result<Option<Json>> {
    let mut length = None;
    loop {
        let mut line = Vec::new();
        if input.by_ref().take(MAX_HEADER_LINE).read_until(b'\n', &mut line)? == 0 {
            return Ok(None);
        }
        let line = String::from_utf8_lossy(&line);
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(v) = line.strip_prefix("Content-Length:") {
            length = v.trim().parse::<usize>().ok();
        }
    }
    // A message whose length can't be used is skipped: what follows is read as
    // the next message's headers.
    let Some(length) = length.filter(|&n| n <= MAX_MESSAGE) else {
        return Ok(Some(Json::Null));
    };
    let mut body = vec![0; length];
    input.read_exact(&mut body)?;
    Ok(Some(serde_json::from_slice(&body).unwrap_or(Json::Null)))
}

impl<W: Write> Server<W> {
    fn send(&mut self, message: &Json) -> std::io::Result<()> {
        let body = message.to_string();
        write!(self.out, "Content-Length: {}\r\n\r\n{body}", body.len())?;
        self.out.flush()
    }

    fn reply(&mut self, id: &Json, result: Json) -> std::io::Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    /// Handles one message; gives whether to keep serving.
    fn handle(&mut self, message: &Json) -> std::io::Result<bool> {
        let method = message["method"].as_str().unwrap_or("");
        let id = message.get("id").cloned();
        let params = &message["params"];
        let uri = params["textDocument"]["uri"].as_str().unwrap_or("").to_string();
        match (method, id) {
            ("initialize", Some(id)) => self.reply(&id, capabilities())?,
            ("shutdown", Some(id)) => {
                self.shutdown = true;
                self.reply(&id, Json::Null)?;
            }
            ("exit", _) => return Ok(false),
            ("textDocument/didOpen", None) => {
                let text = params["textDocument"]["text"].as_str().unwrap_or("").to_string();
                self.update(uri, text)?;
            }
            ("textDocument/didChange", None) => {
                let changes = params["contentChanges"].as_array();
                if let Some(text) = changes.and_then(|c| c.last()).and_then(|c| c["text"].as_str()) {
                    self.update(uri, text.to_string())?;
                }
            }
            ("textDocument/didClose", None) => {
                self.docs.remove(&uri);
                self.send(&json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": { "uri": uri, "diagnostics": [] } }))?;
            }
            (_, Some(id)) => {
                let result = self.docs.get(&uri).map(|doc| answer(doc, method, params));
                match result {
                    Some(Some(result)) => self.reply(&id, result)?,
                    Some(None) | None if is_query(method) => self.reply(&id, Json::Null)?,
                    _ => self.send(&json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("`{method}` is not supported") } }))?,
                }
            }
            _ => {}
        }
        Ok(true)
    }

    fn update(&mut self, uri: String, text: String) -> std::io::Result<()> {
        // A bug in the analysis must not take the editor's server down with it.
        let doc = std::panic::catch_unwind(|| Document::new(&uri, text.clone())).unwrap_or_else(|_| Document::new(&uri, String::new()));
        let diagnostics = doc.diagnostics();
        self.docs.insert(uri.clone(), doc);
        self.send(&json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": { "uri": uri, "diagnostics": diagnostics } }))
    }
}

fn is_query(method: &str) -> bool {
    matches!(method, "textDocument/hover" | "textDocument/completion" | "textDocument/definition" | "textDocument/formatting")
}

fn answer(doc: &Document, method: &str, params: &Json) -> Option<Json> {
    let at = || doc.offset(params["position"]["line"].as_u64().unwrap_or(0), params["position"]["character"].as_u64().unwrap_or(0));
    match method {
        "textDocument/hover" => doc.hover(at()),
        "textDocument/completion" => Some(doc.completions()),
        "textDocument/definition" => doc.definition(at()),
        "textDocument/formatting" => doc.formatting(),
        _ => None,
    }
}

fn capabilities() -> Json {
    json!({
        "capabilities": {
            "textDocumentSync": 1,
            "hoverProvider": true,
            "completionProvider": { "triggerCharacters": [" "] },
            "definitionProvider": true,
            "documentFormattingProvider": true
        },
        "serverInfo": { "name": "huco", "version": env!("CARGO_PKG_VERSION") }
    })
}

#[cfg(test)]
mod tests;
