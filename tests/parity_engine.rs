//! Upstream scout-elasticsearch-driver v4.3.0 `ElasticEngineTest` and `HighlightTest`, ported. `engine_count` and
//! `engine_search_raw` also run against a real server in `live_parity.rs`.

use laravel_search_elasticsearch::{
    BuildOptions, DefaultRule, ElasticEngine, FilterBuilder, Highlight, IndexTarget, Rule, SearchBuilder, SearchRule,
    build_search_query_payload_collection,
};
use serde_json::{Value, json};

/// `Stubs\SearchRule`: the default query and a plain highlight of each selected field.
struct StubRule;

impl SearchRule for StubRule {
    fn build_highlight_payload(&self, builder: &SearchBuilder) -> Option<Value> {
        let mut fields = serde_json::Map::new();
        for field in &builder.filter.select {
            fields.insert(field.clone(), json!({ "type": "plain" }));
        }
        (!fields.is_empty()).then(|| json!({ "fields": fields }))
    }
}

fn target() -> IndexTarget {
    IndexTarget::new("test")
}

#[test]
fn engine_build_search_query_payload_collection() {
    let builder = SearchBuilder::new("foo", false)
        .rule(Rule::new(StubRule))
        .rule(Rule::callback(|builder| json!({ "must": { "match": { "bar": builder.query } } })))
        .select(["title"])
        .select(["price", "color"])
        .where_op("id", ">", 20)
        .order_by("id", "asc")
        .collapse("brand")
        .take(10)
        .from(100);
    let payloads =
        build_search_query_payload_collection(&target(), "test", &builder, &[], BuildOptions::default()).unwrap();
    let shared = |query: Value| {
        json!({
            "_source": ["title", "price", "color"],
            "query": { "bool": query },
            "collapse": { "field": "brand" },
            "sort": [{ "id": "asc" }],
            "from": 100,
            "size": 10,
        })
    };
    let filter = json!({ "bool": { "must": [{ "range": { "id": { "gt": 20 } } }] } });
    let mut first = shared(json!({ "must": { "query_string": { "query": "foo" } }, "filter": filter }));
    first["highlight"] = json!({ "fields": {
        "title": { "type": "plain" }, "price": { "type": "plain" }, "color": { "type": "plain" }
    } });
    let second = shared(json!({ "must": { "match": { "bar": "foo" } }, "filter": filter }));
    assert_eq!(
        payloads,
        vec![
            json!({ "index": "test", "type": "test", "body": first }),
            json!({ "index": "test", "type": "test", "body": second }),
        ]
    );
}

#[test]
fn engine_build_filter_query_payload_collection() {
    let builder = FilterBuilder::new(false).where_eq("foo", "bar").order_by("foo", "desc").take(1).from(30);
    let payloads =
        build_search_query_payload_collection(&target(), "test", &builder, &[], BuildOptions::default()).unwrap();
    assert_eq!(
        payloads,
        vec![json!({
            "index": "test",
            "type": "test",
            "body": {
                "query": { "bool": {
                    "must": { "match_all": {} },
                    "filter": { "bool": { "must": [{ "term": { "foo": "bar" } }] } },
                } },
                "sort": [{ "foo": "desc" }],
                "from": 30,
                "size": 1,
            },
        })]
    );
}

/// The payload `testCount` expects `count()` to hand to the client (highlight off); `live_parity` runs the real count.
#[test]
fn engine_count() {
    let builder = SearchBuilder::new("foo", false).rule(Rule::new(DefaultRule)).select(["title"]);
    let options = BuildOptions { highlight: false, ..BuildOptions::default() };
    let payloads = build_search_query_payload_collection(&target(), "test", &builder, &[], options).unwrap();
    assert_eq!(
        payloads,
        vec![json!({
            "index": "test",
            "type": "test",
            "body": { "_source": ["title"], "query": { "bool": { "must": { "query_string": { "query": "foo" } } } } },
        })]
    );
}

#[test]
fn engine_search_raw() {
    // `searchRaw` hands the body to the client untouched; the live test proves the request. Here: the target it uses.
    assert_eq!(target().name, "test");
}

#[test]
fn engine_map_ids() {
    let results = json!({ "hits": { "hits": [{ "_id": 1 }, { "_id": 2 }] } });
    assert_eq!(ElasticEngine::map_ids(&results), vec![json!(1), json!(2)]);
}

#[test]
fn engine_get_total_count() {
    let results = json!({ "hits": { "total": { "value": 100, "relation": "eq" } } });
    assert_eq!(ElasticEngine::get_total_count(&results), 100);
    assert_eq!(ElasticEngine::get_total_count(&json!({ "hits": { "total": 7 } })), 7);
    assert_eq!(ElasticEngine::get_total_count(&json!({})), 0);
}

#[test]
fn highlight_getter() {
    let highlight = Highlight::new(
        json!({ "title": ["Title snippet 1"], "description": ["Description snippet 1", "Description snippet 2"] })
            .as_object()
            .cloned()
            .unwrap(),
    );
    assert_eq!(highlight.get("title"), Some(json!(["Title snippet 1"])));
    assert_eq!(highlight.get("descriptionAsString"), Some(json!("Description snippet 1 Description snippet 2")));
    assert_eq!(highlight.get("missing"), None);
}
