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
fn saving_rechecks_stored_document_and_publishes_diagnostics() {
    let mut server = TestHelper::new();
    let id = server.initialize();
    let response = server.response(id);
    assert_eq!(
        response["result"]["capabilities"]["textDocumentSync"]["save"],
        true
    );
    server.initialized();

    server.send(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": {"textDocument": {"uri": "file:///save.json", "languageId": "json", "version": 1, "text": "{}"}}
    }));
    assert_eq!(
        receive_diagnostics(&mut server)["params"]["diagnostics"],
        json!([])
    );

    server.send(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didChange",
        "params": {"textDocument": {"uri": "file:///save.json", "version": 2}, "contentChanges": [{"text": "{"}]}
    }));
    receive_diagnostics(&mut server);

    server.send(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didSave",
        "params": {"textDocument": {"uri": "file:///save.json"}}
    }));
    let message = receive_diagnostics(&mut server);
    assert_eq!(message["params"]["uri"], "file:///save.json");
    assert!(
        !message["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    server.send(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didSave",
        "params": {"textDocument": {"uri": "file:///save.json"}, "text": "{}"}
    }));
    let message = receive_diagnostics(&mut server);
    assert_eq!(message["params"]["diagnostics"], json!([]));

    let id = server.shutdown();
    server.response(id);
    server.exit();
}
