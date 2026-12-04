//! Upstream scout-elasticsearch-driver v4.3.0 `tests/Builders/*`, ported.

use laravel_search_elasticsearch::{DefaultRule, FilterBuilder, Rule, SearchBuilder};
use serde_json::{Value, json};

fn builder() -> FilterBuilder {
    FilterBuilder::new(false)
}

#[test]
fn search_builder_rule() {
    let builder = SearchBuilder::new("qwerty", false)
        .rule(Rule::new(DefaultRule))
        .rule(Rule::callback(|builder| json!({ "must": { "match": { "foo": builder.query } } })));
    assert_eq!(builder.rules.len(), 2);
    assert!(matches!(builder.rules[0], Rule::Rule(_)));
    let Rule::Callback(callback) = &builder.rules[1] else { panic!("second rule is a callback") };
    assert_eq!(callback(&builder), json!({ "must": { "match": { "foo": "qwerty" } } }));
}

#[test]
fn filter_builder_creation_with_soft_delete() {
    assert_eq!(
        FilterBuilder::new(true).wheres(),
        json!({ "must": [{ "term": { "__soft_deleted": 0 } }], "must_not": [] })
    );
}

#[test]
fn filter_builder_creation_without_soft_delete() {
    assert_eq!(builder().wheres(), json!({ "must": [], "must_not": [] }));
}

#[test]
fn filter_builder_where_eq() {
    let wheres = builder().where_eq("foo", 0).where_op("bar", "=", 1).wheres();
    assert_eq!(wheres, json!({ "must": [{ "term": { "foo": 0 } }, { "term": { "bar": 1 } }], "must_not": [] }));
}

#[test]
fn filter_builder_where_not_eq() {
    assert_eq!(
        builder().where_op("foo", "!=", "bar").wheres(),
        json!({ "must": [], "must_not": [{ "term": { "foo": "bar" } }] })
    );
    assert_eq!(
        builder().where_op("foo", "<>", "bar").wheres(),
        json!({ "must": [], "must_not": [{ "term": { "foo": "bar" } }] })
    );
}

#[test]
fn filter_builder_where_gt() {
    assert_eq!(
        builder().where_op("foo", ">", 0).wheres(),
        json!({ "must": [{ "range": { "foo": { "gt": 0 } } }], "must_not": [] })
    );
}

#[test]
fn filter_builder_where_gte() {
    assert_eq!(
        builder().where_op("foo", ">=", 0).wheres(),
        json!({ "must": [{ "range": { "foo": { "gte": 0 } } }], "must_not": [] })
    );
}

#[test]
fn filter_builder_where_lt() {
    assert_eq!(
        builder().where_op("foo", "<", 0).wheres(),
        json!({ "must": [{ "range": { "foo": { "lt": 0 } } }], "must_not": [] })
    );
}

/// Upstream's `testWhereLte` calls `>=` by mistake; it is ported as written.
#[test]
fn filter_builder_where_lte() {
    assert_eq!(
        builder().where_op("foo", ">=", 0).wheres(),
        json!({ "must": [{ "range": { "foo": { "gte": 0 } } }], "must_not": [] })
    );
}

/// What `testWhereLte` meant to test.
#[test]
fn filter_builder_where_lte_real() {
    assert_eq!(
        builder().where_op("foo", "<=", 0).wheres(),
        json!({ "must": [{ "range": { "foo": { "lte": 0 } } }], "must_not": [] })
    );
}

#[test]
fn filter_builder_where_in() {
    assert_eq!(
        builder().where_in("foo", vec![json!(0), json!(1)]).wheres(),
        json!({ "must": [{ "terms": { "foo": [0, 1] } }], "must_not": [] })
    );
}

#[test]
fn filter_builder_where_not_in() {
    assert_eq!(
        builder().where_not_in("foo", vec![json!(0), json!(1)]).wheres(),
        json!({ "must": [], "must_not": [{ "terms": { "foo": [0, 1] } }] })
    );
}

#[test]
fn filter_builder_where_between() {
    assert_eq!(
        builder().where_between("foo", 0, 10).wheres(),
        json!({ "must": [{ "range": { "foo": { "gte": 0, "lte": 10 } } }], "must_not": [] })
    );
}

#[test]
fn filter_builder_where_not_between() {
    assert_eq!(
        builder().where_not_between("foo", 0, 10).wheres(),
        json!({ "must": [], "must_not": [{ "range": { "foo": { "gte": 0, "lte": 10 } } }] })
    );
}

#[test]
fn filter_builder_where_exists() {
    assert_eq!(
        builder().where_exists("foo").wheres(),
        json!({ "must": [{ "exists": { "field": "foo" } }], "must_not": [] })
    );
}

#[test]
fn filter_builder_where_not_exists() {
    assert_eq!(
        builder().where_not_exists("foo").wheres(),
        json!({ "must": [], "must_not": [{ "exists": { "field": "foo" } }] })
    );
}

#[test]
fn filter_builder_where_match() {
    assert_eq!(
        builder().where_match("tags", "travel").where_match("tags", "spain").wheres(),
        json!({ "must": [{ "match": { "tags": "travel" } }, { "match": { "tags": "spain" } }], "must_not": [] })
    );
}

#[test]
fn filter_builder_where_not_match() {
    assert_eq!(
        builder().where_not_match("tags", "travel").where_not_match("tags", "spain").wheres(),
        json!({ "must": [], "must_not": [{ "match": { "tags": "travel" } }, { "match": { "tags": "spain" } }] })
    );
}

#[test]
fn filter_builder_where_regexp() {
    let wheres = builder().where_regexp("foo", ".*", None).where_regexp("bar", "^test.*", Some("EMPTY|NONE")).wheres();
    assert_eq!(
        wheres,
        json!({
            "must": [
                { "regexp": { "foo": { "value": ".*", "flags": "ALL" } } },
                { "regexp": { "bar": { "value": "^test.*", "flags": "EMPTY|NONE" } } },
            ],
            "must_not": [],
        })
    );
}

#[test]
fn filter_builder_when() {
    let wheres = builder()
        .when(false, |builder| builder.where_eq("case0", 0))
        .when_else(false, |builder| builder.where_eq("case1", 1), |builder| builder.where_eq("case2", 2))
        .when(true, |builder| builder.where_eq("case3", 3))
        .wheres();
    assert_eq!(wheres, json!({ "must": [{ "term": { "case2": 2 } }, { "term": { "case3": 3 } }], "must_not": [] }));
}

#[test]
fn filter_builder_where_geo_distance() {
    assert_eq!(
        builder().where_geo_distance("foo", json!([-20, 30]), "10m").wheres(),
        json!({ "must": [{ "geo_distance": { "distance": "10m", "foo": [-20, 30] } }], "must_not": [] })
    );
}

#[test]
fn filter_builder_where_geo_bounding_box() {
    let value = json!({ "top_left": [-5, 10], "bottom_right": [-20, 30] });
    assert_eq!(
        builder().where_geo_bounding_box("foo", value.clone()).wheres(),
        json!({ "must": [{ "geo_bounding_box": { "foo": value } }], "must_not": [] })
    );
}

#[test]
fn filter_builder_where_geo_polygon() {
    let points = json!([[-70, 40], [-80, 30], [-90, 20]]);
    assert_eq!(
        builder().where_geo_polygon("foo", points.clone()).wheres(),
        json!({ "must": [{ "geo_polygon": { "foo": { "points": points } } }], "must_not": [] })
    );
}

#[test]
fn filter_builder_where_geo_shape() {
    let shape = json!({ "type": "circle", "radius": "1km", "coordinates": [4.89994, 52.37815] });
    assert_eq!(
        builder().where_geo_shape("foo", shape.clone(), Some("WITHIN")).wheres(),
        json!({ "must": [{ "geo_shape": { "foo": { "shape": shape, "relation": "WITHIN" } } }], "must_not": [] })
    );
    assert_eq!(
        builder().where_geo_shape("foo", shape, None).wheres()["must"][0]["geo_shape"]["foo"]["relation"],
        "INTERSECTS"
    );
}

#[test]
fn filter_builder_order_by() {
    let builder = builder().order_by("foo", "asc").order_by("bar", "DESC");
    assert_eq!(builder.orders, vec![json!({ "foo": "asc" }), json!({ "bar": "desc" })]);
}

#[test]
fn filter_builder_order_raw() {
    let raw = json!({ "_geo_distance": { "coordinates": { "lat": 51.507351, "lon": -0.127758 }, "order": "asc", "unit": "m" } });
    assert_eq!(builder().order_raw(raw.clone()).orders, vec![raw]);
}

#[test]
fn filter_builder_with() {
    assert_eq!(builder().with("RelatedModel").with, Some(json!("RelatedModel")));
}

#[test]
fn filter_builder_from() {
    assert_eq!(builder().offset, None);
    assert_eq!(builder().from(100).offset, Some(100));
}

#[test]
fn filter_builder_collapse() {
    assert_eq!(builder().collapse("foo").collapse.as_deref(), Some("foo"));
}

#[test]
fn filter_builder_select() {
    assert_eq!(builder().select(["foo", "bar"]).select, vec!["foo", "bar"]);
}

#[test]
fn filter_builder_with_trashed() {
    let wheres = FilterBuilder::new(true).with_trashed().where_eq("foo", "bar").wheres();
    assert_eq!(wheres, json!({ "must": [{ "term": { "foo": "bar" } }], "must_not": [] }));
}

#[test]
fn filter_builder_only_trashed() {
    let wheres = FilterBuilder::new(true).only_trashed().where_eq("foo", "bar").wheres();
    assert_eq!(
        wheres,
        json!({ "must": [{ "term": { "__soft_deleted": 1 } }, { "term": { "foo": "bar" } }], "must_not": [] })
    );
}

#[test]
fn filter_builder_min_score() {
    assert_eq!(builder().min_score, None);
    assert_eq!(builder().min_score(0.5).min_score, Some(0.5));
    let _: Value = builder().options();
}
