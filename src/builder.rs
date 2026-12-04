//! `ScoutElastic\Builders\FilterBuilder` and `SearchBuilder`, ported one to one.
//!
//! A builder collects `wheres` (the `must` / `must_not` filter clauses), orders, `select`, `collapse` and
//! `min_score`. Build the payloads with
//! [`build_search_query_payload_collection`](crate::build_search_query_payload_collection), or hand the builder's
//! [`options`](FilterBuilder::options) to `Model::search(..).options(..)` so the Laravel search sends them through the
//! engine.

use serde_json::{Value, json};

use crate::rule::Rule;

/// The key of the engine's own options inside `Search::options`.
pub const OPTIONS_KEY: &str = "elasticsearch";

/// The filter builder: filters, orders and window of a search without query text (a `match_all` query).
#[derive(Debug, Clone, PartialEq)]
pub struct FilterBuilder {
    /// The `must` clauses of `query.bool.filter.bool`.
    pub must: Vec<Value>,
    /// The `must_not` clauses of `query.bool.filter.bool`.
    pub must_not: Vec<Value>,
    /// The relations to load (kept for parity; Laravel for Rust loads models in `Searchable::indexed`).
    pub with: Option<Value>,
    /// `from`.
    pub offset: Option<u64>,
    /// `size`.
    pub limit: Option<u64>,
    /// `collapse.field`.
    pub collapse: Option<String>,
    /// `_source`.
    pub select: Vec<String>,
    /// `min_score`.
    pub min_score: Option<f64>,
    /// `sort`.
    pub orders: Vec<Value>,
}

impl FilterBuilder {
    /// A builder. With `soft_delete`, it only finds documents whose `__soft_deleted` is `0`.
    #[must_use]
    pub fn new(soft_delete: bool) -> Self {
        let must = if soft_delete { vec![json!({ "term": { "__soft_deleted": 0 } })] } else { Vec::new() };
        Self {
            must,
            must_not: Vec::new(),
            with: None,
            offset: None,
            limit: None,
            collapse: None,
            select: Vec::new(),
            min_score: None,
            orders: Vec::new(),
        }
    }

    /// `wheres` as PHP stores it: `{"must": [...], "must_not": [...]}`.
    #[must_use]
    pub fn wheres(&self) -> Value {
        json!({ "must": self.must, "must_not": self.must_not })
    }

    /// `where($field, $value)`: a `term` clause.
    #[must_use]
    pub fn where_eq(self, field: &str, value: impl Into<Value>) -> Self {
        self.where_op(field, "=", value)
    }

    /// `where($field, $operator, $value)` with `=`, `>`, `<`, `>=`, `<=`, `!=` or `<>`. Another operator adds nothing.
    #[must_use]
    pub fn where_op(mut self, field: &str, operator: &str, value: impl Into<Value>) -> Self {
        let value = value.into();
        let range = |bound: &str| json!({ "range": { field: { bound: value } } });
        match operator {
            "=" => self.must.push(json!({ "term": { field: value } })),
            ">" => self.must.push(range("gt")),
            "<" => self.must.push(range("lt")),
            ">=" => self.must.push(range("gte")),
            "<=" => self.must.push(range("lte")),
            "!=" | "<>" => self.must_not.push(json!({ "term": { field: value } })),
            _ => {}
        }
        self
    }

    /// `whereIn`: a `terms` clause.
    #[must_use]
    pub fn where_in(mut self, field: &str, values: impl IntoIterator<Item = Value>) -> Self {
        let values: Vec<Value> = values.into_iter().collect();
        self.must.push(json!({ "terms": { field: values } }));
        self
    }

    /// `whereNotIn`.
    #[must_use]
    pub fn where_not_in(mut self, field: &str, values: impl IntoIterator<Item = Value>) -> Self {
        let values: Vec<Value> = values.into_iter().collect();
        self.must_not.push(json!({ "terms": { field: values } }));
        self
    }

    /// `whereBetween`: `gte` and `lte`.
    #[must_use]
    pub fn where_between(mut self, field: &str, low: impl Into<Value>, high: impl Into<Value>) -> Self {
        self.must.push(json!({ "range": { field: { "gte": low.into(), "lte": high.into() } } }));
        self
    }

    /// `whereNotBetween`.
    #[must_use]
    pub fn where_not_between(mut self, field: &str, low: impl Into<Value>, high: impl Into<Value>) -> Self {
        self.must_not.push(json!({ "range": { field: { "gte": low.into(), "lte": high.into() } } }));
        self
    }

    /// `whereExists`.
    #[must_use]
    pub fn where_exists(mut self, field: &str) -> Self {
        self.must.push(json!({ "exists": { "field": field } }));
        self
    }

    /// `whereNotExists`.
    #[must_use]
    pub fn where_not_exists(mut self, field: &str) -> Self {
        self.must_not.push(json!({ "exists": { "field": field } }));
        self
    }

    /// `whereMatch`.
    #[must_use]
    pub fn where_match(mut self, field: &str, value: impl Into<Value>) -> Self {
        self.must.push(json!({ "match": { field: value.into() } }));
        self
    }

    /// `whereNotMatch`.
    #[must_use]
    pub fn where_not_match(mut self, field: &str, value: impl Into<Value>) -> Self {
        self.must_not.push(json!({ "match": { field: value.into() } }));
        self
    }

    /// `whereRegexp` (`flags` is `ALL` in PHP when omitted).
    #[must_use]
    pub fn where_regexp(mut self, field: &str, value: &str, flags: Option<&str>) -> Self {
        self.must.push(json!({ "regexp": { field: { "value": value, "flags": flags.unwrap_or("ALL") } } }));
        self
    }

    /// `whereGeoDistance`.
    #[must_use]
    pub fn where_geo_distance(mut self, field: &str, value: impl Into<Value>, distance: &str) -> Self {
        self.must.push(json!({ "geo_distance": { "distance": distance, field: value.into() } }));
        self
    }

    /// `whereGeoBoundingBox`.
    #[must_use]
    pub fn where_geo_bounding_box(mut self, field: &str, value: impl Into<Value>) -> Self {
        self.must.push(json!({ "geo_bounding_box": { field: value.into() } }));
        self
    }

    /// `whereGeoPolygon`.
    #[must_use]
    pub fn where_geo_polygon(mut self, field: &str, points: impl Into<Value>) -> Self {
        self.must.push(json!({ "geo_polygon": { field: { "points": points.into() } } }));
        self
    }

    /// `whereGeoShape` (`relation` is `INTERSECTS` in PHP when omitted).
    #[must_use]
    pub fn where_geo_shape(mut self, field: &str, shape: impl Into<Value>, relation: Option<&str>) -> Self {
        self.must.push(
            json!({ "geo_shape": { field: { "shape": shape.into(), "relation": relation.unwrap_or("INTERSECTS") } } }),
        );
        self
    }

    /// `orderBy`: `asc` for anything but `desc`.
    #[must_use]
    pub fn order_by(mut self, field: &str, direction: &str) -> Self {
        let direction = if direction.eq_ignore_ascii_case("asc") { "asc" } else { "desc" };
        self.orders.push(json!({ field: direction }));
        self
    }

    /// `orderRaw`.
    #[must_use]
    pub fn order_raw(mut self, payload: Value) -> Self {
        self.orders.push(payload);
        self
    }

    /// `when`: apply `callback` when the condition holds.
    #[must_use]
    pub fn when(self, condition: bool, callback: impl FnOnce(Self) -> Self) -> Self {
        if condition { callback(self) } else { self }
    }

    /// `when` with a default for the other case.
    #[must_use]
    pub fn when_else(
        self,
        condition: bool,
        callback: impl FnOnce(Self) -> Self,
        default: impl FnOnce(Self) -> Self,
    ) -> Self {
        if condition { callback(self) } else { default(self) }
    }

    /// `with`.
    #[must_use]
    pub fn with(mut self, relations: impl Into<Value>) -> Self {
        self.with = Some(relations.into());
        self
    }

    /// `from`.
    #[must_use]
    pub const fn from(mut self, offset: u64) -> Self {
        self.offset = Some(offset);
        self
    }

    /// `take`.
    #[must_use]
    pub const fn take(mut self, limit: u64) -> Self {
        self.limit = Some(limit);
        self
    }

    /// `collapse`.
    #[must_use]
    pub fn collapse(mut self, field: &str) -> Self {
        self.collapse = Some(field.to_owned());
        self
    }

    /// `select`: add fields to `_source`.
    #[must_use]
    pub fn select<S: AsRef<str>>(mut self, fields: impl IntoIterator<Item = S>) -> Self {
        self.select.extend(fields.into_iter().map(|field| field.as_ref().to_owned()));
        self
    }

    /// `minScore`.
    #[must_use]
    pub const fn min_score(mut self, score: f64) -> Self {
        self.min_score = Some(score);
        self
    }

    /// `withTrashed`: drop the `__soft_deleted = 0` filter.
    #[must_use]
    pub fn with_trashed(mut self) -> Self {
        self.must.retain(|clause| clause.pointer("/term/__soft_deleted") != Some(&json!(0)));
        self
    }

    /// `onlyTrashed`: only documents whose `__soft_deleted` is `1`.
    #[must_use]
    pub fn only_trashed(mut self) -> Self {
        self = self.with_trashed();
        self.must.push(json!({ "term": { "__soft_deleted": 1 } }));
        self
    }

    /// The builder as the engine's options for `Model::search(terms).options(..)`: the clauses, orders, `_source`,
    /// `collapse` and `min_score` are sent with the Laravel search's own filters, sort and window. Offset and limit
    /// come from the Laravel search (`limit`, `paginate`), not from the builder.
    #[must_use]
    pub fn options(&self) -> Value {
        let mut spec = serde_json::Map::new();
        // The soft-delete clauses travel as flags: the engine adds its own `__soft_deleted` filter from them.
        let trashed = |clause: &Value, wanted: i64| clause.pointer("/term/__soft_deleted") == Some(&json!(wanted));
        let only_trashed = self.must.iter().any(|clause| trashed(clause, 1));
        let hides_trashed = self.must.iter().any(|clause| trashed(clause, 0));
        let must: Vec<&Value> =
            self.must.iter().filter(|clause| clause.pointer("/term/__soft_deleted").is_none()).collect();
        spec.insert("only_trashed".into(), json!(only_trashed));
        spec.insert("with_trashed".into(), json!(!only_trashed && !hides_trashed));
        spec.insert("must".into(), json!(must));
        spec.insert("must_not".into(), json!(self.must_not));
        spec.insert("orders".into(), json!(self.orders));
        spec.insert("select".into(), json!(self.select));
        if let Some(collapse) = &self.collapse {
            spec.insert("collapse".into(), json!(collapse));
        }
        if let Some(score) = self.min_score {
            spec.insert("min_score".into(), json!(score));
        }
        json!({ OPTIONS_KEY: spec })
    }
}

/// The search builder: a [`FilterBuilder`] with query terms and rules.
#[derive(Debug, Clone)]
pub struct SearchBuilder {
    /// The filter part.
    pub filter: FilterBuilder,
    /// The query terms (`$builder->query`).
    pub query: String,
    /// The rules, tried in order until one finds documents.
    pub rules: Vec<Rule>,
}

macro_rules! forward {
    ($($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) ;)*) => { $(
        $(#[$doc])*
        #[must_use]
        pub fn $name(mut self, $($arg: $ty),*) -> Self { self.filter = self.filter.$name($($arg),*); self }
    )* };
}

impl SearchBuilder {
    /// A builder searching `query`.
    #[must_use]
    pub fn new(query: impl Into<String>, soft_delete: bool) -> Self {
        Self { filter: FilterBuilder::new(soft_delete), query: query.into(), rules: Vec::new() }
    }

    /// `rule`: add a rule.
    #[must_use]
    pub fn rule(mut self, rule: Rule) -> Self {
        self.rules.push(rule);
        self
    }

    /// `when`.
    #[must_use]
    pub fn when(self, condition: bool, callback: impl FnOnce(Self) -> Self) -> Self {
        if condition { callback(self) } else { self }
    }

    /// The wheres of the filter part.
    #[must_use]
    pub fn wheres(&self) -> Value {
        self.filter.wheres()
    }

    /// The options for `Model::search(..).options(..)`.
    #[must_use]
    pub fn options(&self) -> Value {
        self.filter.options()
    }

    forward! {
        /// See [`FilterBuilder::where_eq`].
        where_eq(field: &str, value: impl Into<Value>);
        /// See [`FilterBuilder::where_op`].
        where_op(field: &str, operator: &str, value: impl Into<Value>);
        /// See [`FilterBuilder::where_in`].
        where_in(field: &str, values: Vec<Value>);
        /// See [`FilterBuilder::where_not_in`].
        where_not_in(field: &str, values: Vec<Value>);
        /// See [`FilterBuilder::where_between`].
        where_between(field: &str, low: impl Into<Value>, high: impl Into<Value>);
        /// See [`FilterBuilder::where_not_between`].
        where_not_between(field: &str, low: impl Into<Value>, high: impl Into<Value>);
        /// See [`FilterBuilder::where_exists`].
        where_exists(field: &str);
        /// See [`FilterBuilder::where_not_exists`].
        where_not_exists(field: &str);
        /// See [`FilterBuilder::where_match`].
        where_match(field: &str, value: impl Into<Value>);
        /// See [`FilterBuilder::where_not_match`].
        where_not_match(field: &str, value: impl Into<Value>);
        /// See [`FilterBuilder::order_by`].
        order_by(field: &str, direction: &str);
        /// See [`FilterBuilder::from`].
        from(offset: u64);
        /// See [`FilterBuilder::take`].
        take(limit: u64);
        /// See [`FilterBuilder::collapse`].
        collapse(field: &str);
        /// See [`FilterBuilder::min_score`].
        min_score(score: f64);
        /// See [`FilterBuilder::with_trashed`].
        with_trashed();
        /// See [`FilterBuilder::only_trashed`].
        only_trashed();
    }

    /// See [`FilterBuilder::select`].
    #[must_use]
    pub fn select<S: AsRef<str>>(mut self, fields: impl IntoIterator<Item = S>) -> Self {
        self.filter = self.filter.select(fields);
        self
    }
}

/// What both builders give the payload builder: the filter part, and the query and rules for a search.
pub trait QueryBuilder {
    /// The filter part.
    fn filter_builder(&self) -> &FilterBuilder;
    /// The search part, `None` for a plain filter builder (a `match_all` query).
    fn search_builder(&self) -> Option<&SearchBuilder>;
}

impl QueryBuilder for FilterBuilder {
    fn filter_builder(&self) -> &FilterBuilder {
        self
    }
    fn search_builder(&self) -> Option<&SearchBuilder> {
        None
    }
}

impl QueryBuilder for SearchBuilder {
    fn filter_builder(&self) -> &FilterBuilder {
        &self.filter
    }
    fn search_builder(&self) -> Option<&SearchBuilder> {
        Some(self)
    }
}
