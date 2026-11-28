mod helpers;

use helpers::TestHelper;
use serde_json::json;

#[test]
fn opening_invalid_json_publishes_syntax_diagnostics() {
    let mut server = TestHelper::new();
    let id = server.initialize();
    let response = server.response(id);
    assert_eq!(
        response["result"]["capabilities"]["textDocumentSync"]["openClose"],
        true
    );
    server.initialized();

    server.send(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {
            "textDocument": {
                "uri": "file:///invalid.json",
                "languageId": "json",
                "version": 1,
                "text": "{ invalid }"
            }
        }
    }));

    loop {
        let message = server.receive();
        if message["method"] == "textDocument/publishDiagnostics" {
            assert_eq!(message["params"]["uri"], "file:///invalid.json");
            assert!(
                !message["params"]["diagnostics"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
            break;
        }
    }

    let id = server.shutdown();
    server.response(id);
    server.exit();
}

#[test]
fn opening_valid_json_publishes_empty_diagnostics() {
    let mut server = TestHelper::new();
    let id = server.initialize();
    server.response(id);
    server.initialized();

    server.send(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {
            "textDocument": {
                "uri": "file:///valid.json",
                "languageId": "json",
                "version": 2,
                "text": "{\"name\": \"hello\"}"
            }
        }
    }));

    loop {
        let message = server.receive();
        if message["method"] == "textDocument/publishDiagnostics" {
            assert_eq!(message["params"]["uri"], "file:///valid.json");
            assert_eq!(message["params"]["version"], 2);
            assert_eq!(message["params"]["diagnostics"], json!([]));
            break;
        }
    }

    let id = server.shutdown();
    server.response(id);
    server.exit();
}
