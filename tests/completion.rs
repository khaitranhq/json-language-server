mod helpers;

use helpers::TestHelper;
use serde_json::json;

#[test]
fn suggests_schema_properties_for_an_open_object() {
    let mut server = TestHelper::new();
    server.send(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "processId":null,"capabilities":{},"initializationOptions":{"schema":{
            "type":"object","properties":{"name":{"type":"string","description":"Display name"},"age":{"type":"integer"}}
        }}
    }}));
    let response = server.response(1);
    assert!(response["result"]["capabilities"]["completionProvider"].is_object());
    server.initialized();
    server.send(
        &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{
            "uri":"file:///example.json","languageId":"json","version":1,"text":"{\n  \n}"
        }}}),
    );
    server.receive();
    server.send(
        &json!({"jsonrpc":"2.0","id":2,"method":"textDocument/completion","params":{
            "textDocument":{"uri":"file:///example.json"},"position":{"line":1,"character":2}
        }}),
    );
    let response = server.response(2);
    let items = response["result"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .any(|item| item["label"] == "name" && item["detail"] == "Display name")
    );
    let id = server.shutdown();
    server.response(id);
    server.exit();
}

#[test]
fn existing_properties_are_not_suggested() {
    let mut server = TestHelper::new();
    server.send(
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "processId":null,"capabilities":{},"initializationOptions":{"schema":{
                "properties":{"name":{"description":"Name"},"age":{}}
            }}
        }}),
    );
    server.response(1);
    server.initialized();
    server.send(&json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{
        "uri":"file:///present.json","languageId":"json","version":1,"text":"{\"name\": \"Ada\",  }"
    }}}));
    server.receive();
    server.send(
        &json!({"jsonrpc":"2.0","id":2,"method":"textDocument/completion","params":{
            "textDocument":{"uri":"file:///present.json"},"position":{"line":0,"character":16}
        }}),
    );
    let items = server.response(2)["result"].as_array().unwrap().clone();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["label"], "age");
    let id = server.shutdown();
    server.response(id);
    server.exit();
}

#[test]
fn properties_after_cursor_are_not_suggested() {
    let mut server = TestHelper::new();
    server.send(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "processId":null,"capabilities":{},"initializationOptions":{"schema":{"properties":{"name":{},"age":{}}}}
    }}));
    server.response(1);
    server.initialized();
    server.send(&json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{
        "uri":"file:///later.json","languageId":"json","version":1,"text":"{\"age\": 1, \"name\": \"Ada\"}"
    }}}));
    server.receive();
    server.send(
        &json!({"jsonrpc":"2.0","id":2,"method":"textDocument/completion","params":{
            "textDocument":{"uri":"file:///later.json"},"position":{"line":0,"character":11}
        }}),
    );
    assert_eq!(server.response(2)["result"], json!([]));
    let id = server.shutdown();
    server.response(id);
    server.exit();
}

#[test]
fn suggests_properties_inside_array_items() {
    let mut server = TestHelper::new();
    server.send(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "processId":null,"capabilities":{},"initializationOptions":{"schema":{
            "type":"array","items":{"type":"object","properties":{"name":{"description":"Name"}}}
        }}
    }}));
    server.response(1);
    server.initialized();
    server.send(
        &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{
            "uri":"file:///array.json","languageId":"json","version":1,"text":"[{ }]"
        }}}),
    );
    server.receive();
    server.send(
        &json!({"jsonrpc":"2.0","id":2,"method":"textDocument/completion","params":{
            "textDocument":{"uri":"file:///array.json"},"position":{"line":0,"character":2}
        }}),
    );
    assert_eq!(server.response(2)["result"][0]["label"], "name");
    let id = server.shutdown();
    server.response(id);
    server.exit();
}
