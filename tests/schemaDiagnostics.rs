mod helpers;

use helpers::TestHelper;
use serde_json::json;

fn diagnostics(server: &mut TestHelper) -> serde_json::Value {
    loop {
        let message = server.receive();
        if message["method"] == "textDocument/publishDiagnostics" {
            return message["params"]["diagnostics"].clone();
        }
    }
}

#[test]
fn schema_errors_are_published_and_cleared_after_change() {
    let mut server = TestHelper::new();
    server.send(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "processId":null,"capabilities":{},"initializationOptions":{"schema":{
            "type":"object","required":["name"],"properties":{"name":{"type":"string","enum":["Ada"]}}
        }}
    }}));
    server.response(1);
    server.initialized();
    server.send(
        &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{
            "uri":"file:///schema.json","languageId":"json","version":1,"text":"{}"
        }}}),
    );
    let message = diagnostics(&mut server);
    assert_eq!(message[0]["message"], "Missing required property: name");
    assert_eq!(message[0]["source"], "json-schema");
    server.send(&json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{
        "textDocument":{"uri":"file:///schema.json","version":2},"contentChanges":[{"text":"{\"name\": 42}"}]
    }}));
    let errors = diagnostics(&mut server);
    assert_eq!(errors[0]["message"], "Expected string");
    assert_eq!(errors[0]["range"]["start"], json!({"line":0,"character":9}));
    assert_eq!(errors[0]["range"]["end"], json!({"line":0,"character":11}));
    server.send(
        &json!({"jsonrpc":"2.0","method":"textDocument/didSave","params":{
            "textDocument":{"uri":"file:///schema.json"},"text":"{\"name\": \"Bob\"}"
        }}),
    );
    assert_eq!(
        diagnostics(&mut server)[0]["message"],
        "Value is not in enum"
    );
    server.send(&json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{
        "textDocument":{"uri":"file:///schema.json","version":3},"contentChanges":[{"text":"{\"name\": \"Ada\"}"}]
    }}));
    assert_eq!(diagnostics(&mut server), json!([]));
    let id = server.shutdown();
    server.response(id);
    server.exit();
}

#[test]
fn validates_array_items_and_supported_constraints() {
    let mut server = TestHelper::new();
    server.send(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "processId":null,"capabilities":{},"initializationOptions":{"schema":{
            "type":"array","items":{"type":"object","additionalProperties":false,
                "properties":{"age":{"type":"integer","minimum":18},"name":{"type":"string","minLength":2}}}
        }}
    }}));
    server.response(1);
    server.initialized();
    server.send(
        &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{
            "uri":"file:///constraints.json","languageId":"json","version":1,
        "text":"[ {\"age\": 20}, {\"age\": 12, \"name\": \"A\", \"extra\": true} ]"
        }}}),
    );
    let errors = diagnostics(&mut server);
    assert_eq!(errors.as_array().unwrap().len(), 3);
    assert!(
        errors
            .as_array()
            .unwrap()
            .iter()
            .any(|error| error["message"] == "Value must be at least 18")
    );
    assert!(
        errors
            .as_array()
            .unwrap()
            .iter()
            .any(|error| error["message"] == "String must have at least 2 characters")
    );
    assert!(
        errors
            .as_array()
            .unwrap()
            .iter()
            .any(|error| error["message"] == "Unexpected property: extra")
    );
    let id = server.shutdown();
    server.response(id);
    server.exit();
}
