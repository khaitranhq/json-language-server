mod helpers;

use helpers::TestHelper;
use serde_json::{Value, json};

fn receive_diagnostics(server: &mut TestHelper) -> Value {
    loop {
        let message = server.receive();
        if message["method"] == "textDocument/publishDiagnostics" {
            return message;
        }
    }
}

#[test]
fn replacing_document_text_updates_diagnostics() {
    let mut server = TestHelper::new();
    let id = server.initialize();
    server.response(id);
    server.initialized();

    server.send(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": {"textDocument": {"uri": "file:///change.json", "languageId": "json", "version": 1, "text": "{"}}
    }));
    receive_diagnostics(&mut server);

    server.send(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didChange",
        "params": {
            "textDocument": {"uri": "file:///change.json", "version": 2},
            "contentChanges": [{"text": "{}"}]
        }
    }));
    let message = receive_diagnostics(&mut server);
    assert_eq!(message["params"]["uri"], "file:///change.json");
    assert_eq!(message["params"]["version"], 2);
    assert_eq!(message["params"]["diagnostics"], json!([]));

    let id = server.shutdown();
    server.response(id);
    server.exit();
}

#[test]
fn ranged_changes_use_utf16_positions_and_update_stored_text_in_order() {
    let mut server = TestHelper::new();
    let id = server.initialize();
    server.response(id);
    server.initialized();
    server.send(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": {"textDocument": {"uri": "file:///range.json", "languageId": "json", "version": 1, "text": "{\n  \"😀\": true\n}"}}
    }));
    receive_diagnostics(&mut server);
    server.send(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didChange",
        "params": {
            "textDocument": {"uri": "file:///range.json", "version": 2},
            "contentChanges": [{"range": {"start": {"line": 1, "character": 8}, "end": {"line": 1, "character": 12}}, "text": "oops"}]
        }
    }));
    let message = receive_diagnostics(&mut server);
    assert_eq!(message["params"]["version"], 2);
    assert!(
        !message["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    server.send(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didChange",
        "params": {
            "textDocument": {"uri": "file:///range.json", "version": 3},
            "contentChanges": [
                {"range": {"start": {"line": 1, "character": 8}, "end": {"line": 1, "character": 12}}, "text": "false"},
                {"range": {"start": {"line": 1, "character": 8}, "end": {"line": 1, "character": 13}}, "text": "true"}
            ]
        }
    }));
    let message = receive_diagnostics(&mut server);
    assert_eq!(message["params"]["version"], 3);
    assert_eq!(message["params"]["diagnostics"], json!([]));
    let id = server.shutdown();
    server.response(id);
    server.exit();
}

#[test]
fn invalid_token_change_highlights_the_token() {
    let mut server = TestHelper::new();
    let id = server.initialize();
    server.response(id);
    server.initialized();
    server.send(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": {"textDocument": {"uri": "file:///token.json", "languageId": "json", "version": 1, "text": "{}"}}
    }));
    receive_diagnostics(&mut server);
    server.send(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didChange",
        "params": {"textDocument": {"uri": "file:///token.json", "version": 2}, "contentChanges": [{"text": "{\"x\": nope}"}]}
    }));
    let message = receive_diagnostics(&mut server);
    let range = &message["params"]["diagnostics"][0]["range"];
    assert_eq!(range["start"], json!({"line": 0, "character": 6}));
    assert_eq!(range["end"], json!({"line": 0, "character": 10}));
    let id = server.shutdown();
    server.response(id);
    server.exit();
}
