//! Upstream scout-elasticsearch-driver v4.3.0 `tests/Payloads/*`, ported (see `docs/parity.md`).

use laravel_search_elasticsearch::{DocumentPayload, IndexPayload, IndexTarget, RawPayload, TypePayload};
use serde_json::{Value, json};

fn target(name: &str) -> IndexTarget {
    IndexTarget::new(name).migratable()
}

#[test]
fn raw_payload_set() {
    let payload = RawPayload::new().set("foo.bar", 10);
    assert_eq!(payload.to_value(), json!({ "foo": { "bar": 10 } }));
}

#[test]
fn raw_payload_set_if_not_empty() {
    let payload = RawPayload::new()
        .set_if_not_empty("null", Value::Null)
        .set_if_not_empty("false", false)
        .set_if_not_empty("zero", 0)
        .set_if_not_empty("empty_array", json!([]))
        .set_if_not_empty("empty_string", "")
        .set_if_not_empty("foo", "bar");
    assert_eq!(payload.to_value(), json!({ "foo": "bar" }));
}

#[test]
fn raw_payload_set_if_not_null() {
    let payload = RawPayload::new()
        .set_if_not_null("null", Value::Null)
        .set_if_not_null("false", false)
        .set_if_not_null("zero", 0)
        .set_if_not_null("empty_array", json!([]))
        .set_if_not_null("empty_string", "")
        .set_if_not_null("foo", "bar");
    assert_eq!(
        payload.to_value(),
        json!({ "false": false, "zero": 0, "empty_array": [], "empty_string": "", "foo": "bar" })
    );
}

#[test]
fn raw_payload_has() {
    let payload = RawPayload::new().set("foo.bar", 100);
    assert!(payload.has("foo"));
    assert!(payload.has("foo.bar"));
    assert!(!payload.has("not_exist"));
}

#[test]
fn raw_payload_add() {
    let payload = RawPayload::new().set("foo", 0).add("foo", 1);
    assert_eq!(payload.to_value(), json!({ "foo": [0, 1] }));
}

#[test]
fn raw_payload_add_if_not_empty() {
    let payload = RawPayload::new().add_if_not_empty("foo", 0).add_if_not_empty("foo", 1);
    assert_eq!(payload.to_value(), json!({ "foo": [1] }));
}

#[test]
fn raw_payload_get() {
    let payload = RawPayload::new().set("foo.bar", 0);
    assert_eq!(payload.get_or("foo", Value::Null), json!({ "bar": 0 }));
    assert_eq!(payload.to_value(), json!({ "foo": { "bar": 0 } }));
    assert_eq!(payload.get_or("default", json!({ "value": 1 })), json!({ "value": 1 }));
}

#[test]
fn index_payload_default() {
    let payload = IndexPayload::new(&target("test"));
    assert_eq!(payload.to_value(), json!({ "index": "test" }));
}

#[test]
fn index_payload_use_alias() {
    let payload = IndexPayload::new(&target("foo")).use_alias(&target("foo"), "write").unwrap();
    assert_eq!(payload.to_value(), json!({ "index": "foo_write" }));
    // The PHP configurator without `Migratable` has no write alias getter.
    assert!(IndexPayload::new(&IndexTarget::new("foo")).use_alias(&IndexTarget::new("foo"), "write").is_err());
}

#[test]
fn index_payload_set() {
    let payload = IndexPayload::new(&target("foo")).set("index", "bar").set("settings", json!({ "key": "value" }));
    assert_eq!(payload.to_value(), json!({ "index": "foo", "settings": { "key": "value" } }));
}

#[test]
fn type_payload_default() {
    let payload = TypePayload::new(&target("test"), "test");
    assert_eq!(payload.to_value(), json!({ "index": "test", "type": "test" }));
}

#[test]
fn type_payload_set() {
    let payload = TypePayload::new(&target("foo"), "bar")
        .set("index", "test_index")
        .set("type", "test_type")
        .set("body", json!([]));
    assert_eq!(payload.to_value(), json!({ "index": "foo", "type": "bar", "body": [] }));
}

#[test]
fn document_payload_default() {
    let payload = DocumentPayload::new(&target("test"), "test", json!(1)).unwrap();
    assert_eq!(payload.to_value(), json!({ "index": "test", "type": "test", "id": 1 }));
    assert!(DocumentPayload::new(&target("test"), "test", Value::Null).is_err());
}

#[test]
fn document_payload_set() {
    let payload = DocumentPayload::new(&target("foo"), "bar", json!(1))
        .unwrap()
        .set("index", "test_index")
        .set("type", "test_type")
        .set("id", 2)
        .set("body", json!([]));
    assert_eq!(payload.to_value(), json!({ "index": "foo", "type": "bar", "id": 1, "body": [] }));
}
