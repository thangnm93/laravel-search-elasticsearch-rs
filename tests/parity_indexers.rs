//! Upstream scout-elasticsearch-driver v4.3.0 `tests/Indexers/*`, adapted: the mocked client facade becomes equality on
//! the payload the indexer builds. `tests/live_parity.rs` sends the same payloads to a real Elasticsearch.

use laravel_search_elasticsearch::{BulkIndexer, IndexTarget, IndexedDocument, IndexerOptions, SingleIndexer};
use serde_json::{Map, Value, json};

#[allow(clippy::needless_pass_by_value, reason = "tests pass `json!` literals")]
fn data(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// The three models of `AbstractIndexerTest`: key 1 trashed with `name: foo`, key 2 with `name: bar`, key 3 empty.
fn models() -> Vec<IndexedDocument> {
    vec![
        IndexedDocument::new(1, data(json!({ "name": "foo" }))).trashed(),
        IndexedDocument::new(2, data(json!({ "name": "bar" }))),
        IndexedDocument::new(3, Map::new()),
    ]
}

fn target() -> IndexTarget {
    IndexTarget::new("test")
}

fn options(soft_delete: bool, refresh: Value) -> IndexerOptions {
    IndexerOptions { soft_delete, document_refresh: refresh }
}

#[test]
fn single_indexer_update_with_disabled_soft_delete() {
    let payloads = SingleIndexer::update(&target(), "test", &models(), &options(false, Value::Null)).unwrap();
    assert_eq!(
        payloads,
        vec![
            json!({ "index": "test", "type": "test", "id": 1, "body": { "name": "foo" } }),
            json!({ "index": "test", "type": "test", "id": 2, "body": { "name": "bar" } }),
        ]
    );
}

#[test]
fn single_indexer_update_with_enabled_soft_delete() {
    let payloads = SingleIndexer::update(&target(), "test", &models(), &options(true, Value::Null)).unwrap();
    assert_eq!(
        payloads,
        vec![
            json!({ "index": "test", "type": "test", "id": 1, "body": { "name": "foo", "__soft_deleted": 1 } }),
            json!({ "index": "test", "type": "test", "id": 2, "body": { "name": "bar", "__soft_deleted": 0 } }),
            json!({ "index": "test", "type": "test", "id": 3, "body": { "__soft_deleted": 0 } }),
        ]
    );
}

#[test]
fn single_indexer_update_with_specified_document_refresh_option() {
    let payloads = SingleIndexer::update(&target(), "test", &models(), &options(false, json!("true"))).unwrap();
    assert_eq!(
        payloads,
        vec![
            json!({ "index": "test", "type": "test", "refresh": "true", "id": 1, "body": { "name": "foo" } }),
            json!({ "index": "test", "type": "test", "refresh": "true", "id": 2, "body": { "name": "bar" } }),
        ]
    );
}

#[test]
fn single_indexer_update_uses_the_write_alias() {
    let target = IndexTarget::new("test").migratable();
    let payloads = SingleIndexer::update(&target, "test", &models(), &options(false, Value::Null)).unwrap();
    assert_eq!(payloads[0]["index"], "test_write");
}

#[test]
fn single_indexer_delete() {
    let payloads = SingleIndexer::delete(&target(), "test", &models(), &options(false, Value::Null)).unwrap();
    let expected: Vec<Value> =
        (1..=3).map(|id| json!({ "index": "test", "type": "test", "id": id, "client": { "ignore": 404 } })).collect();
    assert_eq!(payloads, expected);
}

#[test]
fn single_indexer_delete_with_specified_document_refresh_option() {
    let payloads = SingleIndexer::delete(&target(), "test", &models(), &options(false, json!(true))).unwrap();
    let expected: Vec<Value> = (1..=3)
        .map(|id| json!({ "index": "test", "type": "test", "id": id, "refresh": true, "client": { "ignore": 404 } }))
        .collect();
    assert_eq!(payloads, expected);
}

#[test]
fn bulk_indexer_update_with_disabled_soft_delete() {
    let payloads = BulkIndexer::update(&target(), "test", &models(), &options(false, Value::Null)).unwrap();
    assert_eq!(
        payloads,
        vec![json!({
            "index": "test",
            "type": "test",
            "body": [{ "index": { "_id": 1 } }, { "name": "foo" }, { "index": { "_id": 2 } }, { "name": "bar" }],
        })]
    );
}

#[test]
fn bulk_indexer_update_with_enabled_soft_delete() {
    let payloads = BulkIndexer::update(&target(), "test", &models(), &options(true, Value::Null)).unwrap();
    assert_eq!(
        payloads,
        vec![json!({
            "index": "test",
            "type": "test",
            "body": [
                { "index": { "_id": 1 } }, { "name": "foo", "__soft_deleted": 1 },
                { "index": { "_id": 2 } }, { "name": "bar", "__soft_deleted": 0 },
                { "index": { "_id": 3 } }, { "__soft_deleted": 0 },
            ],
        })]
    );
}

#[test]
fn bulk_indexer_update_with_specified_document_refresh_option() {
    let payloads = BulkIndexer::update(&target(), "test", &models(), &options(false, json!("true"))).unwrap();
    assert_eq!(
        payloads,
        vec![json!({
            "index": "test",
            "type": "test",
            "refresh": "true",
            "body": [{ "index": { "_id": 1 } }, { "name": "foo" }, { "index": { "_id": 2 } }, { "name": "bar" }],
        })]
    );
}

#[test]
fn bulk_indexer_delete() {
    let payloads = BulkIndexer::delete(&target(), "test", &models(), &options(false, Value::Null)).unwrap();
    assert_eq!(
        payloads,
        vec![json!({
            "index": "test",
            "type": "test",
            "body": [{ "delete": { "_id": 1 } }, { "delete": { "_id": 2 } }, { "delete": { "_id": 3 } }],
            "client": { "ignore": 404 },
        })]
    );
}

#[test]
fn bulk_indexer_delete_with_specified_document_refresh_option() {
    let payloads = BulkIndexer::delete(&target(), "test", &models(), &options(false, json!(true))).unwrap();
    assert_eq!(
        payloads,
        vec![json!({
            "index": "test",
            "type": "test",
            "body": [{ "delete": { "_id": 1 } }, { "delete": { "_id": 2 } }, { "delete": { "_id": 3 } }],
            "refresh": true,
            "client": { "ignore": 404 },
        })]
    );
}
