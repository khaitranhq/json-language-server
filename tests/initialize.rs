mod helpers;

use helpers::TestHelper;
use serde_json::Value;

#[test]
fn initializes_and_shuts_down() {
    let mut server = TestHelper::new();
    let id = server.initialize();
    let response = server.response(id);
    assert!(response.get("result").is_some(), "{response}");
    server.initialized();
    let id = server.shutdown();
    assert_eq!(server.response(id)["result"], Value::Null);
    server.exit();
}
