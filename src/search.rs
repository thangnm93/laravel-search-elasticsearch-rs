//! Search payloads: `ElasticEngine::buildSearchQueryPayloadCollection`, and the translation of a Laravel `Search` into
//! the PHP builders.

use laravel::search::{Filter, Index, Operator, Search, Sort};
use serde_json::{Map, Value, json};

use crate::builder::{FilterBuilder, OPTIONS_KEY, QueryBuilder, SearchBuilder};
use crate::config::{ElasticsearchConfig, IndexOptions};
use crate::error::{Error, Result};
use crate::mapping::{exact_field, field_name};
use crate::payload::{IndexTarget, TypePayload};
use crate::rule::{DefaultRule, QueryMode, Rule, WeightedRule};

/// What `buildSearchQueryPayloadCollection` reads from `$options`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildOptions {
    /// Build the rules' `highlight` payloads (PHP `$options['highlight'] ?? true`).
    pub highlight: bool,
    /// Add `explain: true`.
    pub explain: bool,
    /// Add `profile: true`.
    pub profile: bool,
}

impl Default for BuildOptions {
    fn default() -> Self {
        Self { highlight: true, explain: false, profile: false }
    }
}

/// One payload per applicable rule, as `ElasticEngine::buildSearchQueryPayloadCollection` builds them.
///
/// `model_rules` are the model's `$searchRules`, used when the builder has none; an empty list means the default rule.
/// A plain [`FilterBuilder`] has no query text: its query is `match_all`.
///
/// # Errors
///
/// Never fails for valid input; the signature keeps room for rules that cannot be built.
pub fn build_search_query_payload_collection(
    target: &IndexTarget,
    type_name: &str,
    builder: &dyn QueryBuilder,
    model_rules: &[Rule],
    options: BuildOptions,
) -> Result<Vec<Value>> {
    let filter = builder.filter_builder();
    let mut payloads: Vec<TypePayload> = Vec::new();
    if let Some(search) = builder.search_builder() {
        let default = [Rule::new(DefaultRule)];
        let rules: &[Rule] = if !search.rules.is_empty() {
            &search.rules
        } else if !model_rules.is_empty() {
            model_rules
        } else {
            &default
        };
        for rule in rules {
            let payload = TypePayload::new(target, type_name);
            match rule {
                Rule::Callback(callback) => {
                    payloads.push(payload.set_if_not_empty("body.query.bool", callback(search)));
                }
                Rule::Rule(rule) => {
                    if !rule.is_applicable(search) {
                        continue;
                    }
                    let mut payload = payload.set_if_not_empty("body.query.bool", rule.build_query_payload(search));
                    if options.highlight
                        && let Some(highlight) = rule.build_highlight_payload(search)
                    {
                        payload = payload.set_if_not_empty("body.highlight", highlight);
                    }
                    payloads.push(payload);
                }
            }
        }
    } else {
        payloads.push(TypePayload::new(target, type_name).set("body.query.bool.must.match_all", json!({})));
    }

    Ok(payloads.into_iter().map(|payload| finish(payload, filter, options)).collect())
}

fn finish(payload: TypePayload, builder: &FilterBuilder, options: BuildOptions) -> Value {
    let mut payload = payload
        .set_if_not_empty("body._source", json!(builder.select))
        .set_if_not_empty("body.collapse.field", json!(builder.collapse))
        .set_if_not_empty("body.sort", json!(builder.orders))
        .set_if_not_empty("body.explain", json!(options.explain))
        .set_if_not_empty("body.profile", json!(options.profile))
        .set_if_not_empty("body.min_score", json!(builder.min_score))
        .set_if_not_null("body.from", json!(builder.offset))
        .set_if_not_null("body.size", json!(builder.limit));
    for (clause, filters) in [("must", &builder.must), ("must_not", &builder.must_not)] {
        let key = format!("body.query.bool.filter.bool.{clause}");
        let mut merged = payload.get_or(&key, json!([])).as_array().cloned().unwrap_or_default();
        merged.extend(filters.iter().cloned());
        payload = payload.set_if_not_empty(&key, Value::Array(merged));
    }

    payload.to_value()
}

/// The engine's own options of a search (`options({"elasticsearch": {..}})`), and the other options that replace
/// request body keys.
#[derive(Debug, Clone, Default)]
pub struct Spec {
    pub(crate) must: Vec<Value>,
    pub(crate) must_not: Vec<Value>,
    pub(crate) orders: Vec<Value>,
    pub(crate) select: Vec<String>,
    pub(crate) collapse: Option<String>,
    pub(crate) min_score: Option<f64>,
    pub(crate) rules: Vec<String>,
    pub(crate) highlight: bool,
    pub(crate) explain: bool,
    pub(crate) profile: bool,
    pub(crate) with_trashed: bool,
    pub(crate) only_trashed: bool,
    pub(crate) body: Map<String, Value>,
}

impl Spec {
    /// Read the options of a Laravel search.
    ///
    /// # Errors
    ///
    /// [`Error::Config`] when the `elasticsearch` option is not an object.
    pub fn from_options(options: &Map<String, Value>) -> Result<Self> {
        let mut spec = Self { highlight: true, ..Self::default() };
        for (key, value) in options {
            if key != OPTIONS_KEY {
                spec.body.insert(key.clone(), value.clone());
                continue;
            }
            let Value::Object(own) = value else {
                return Err(Error::Config(format!("the `{OPTIONS_KEY}` search option must be an object")));
            };
            let list = |name: &str| own.get(name).and_then(Value::as_array).cloned().unwrap_or_default();
            spec.must = list("must");
            spec.must_not = list("must_not");
            spec.orders = list("orders");
            spec.select = list("select").iter().filter_map(|item| item.as_str().map(str::to_owned)).collect();
            spec.rules = list("rules").iter().filter_map(|item| item.as_str().map(str::to_owned)).collect();
            spec.collapse = own.get("collapse").and_then(Value::as_str).map(str::to_owned);
            spec.min_score = own.get("min_score").and_then(Value::as_f64);
            let flag = |name: &str| own.get(name).and_then(Value::as_bool);
            spec.highlight = flag("highlight").unwrap_or(true);
            spec.explain = flag("explain").unwrap_or(false);
            spec.profile = flag("profile").unwrap_or(false);
            spec.with_trashed = flag("with_trashed").unwrap_or(false);
            spec.only_trashed = flag("only_trashed").unwrap_or(false);
        }

        Ok(spec)
    }
}

fn filter_clause(index: &Index, options: &IndexOptions, filter: &Filter) -> (bool, Value) {
    let kind = if filter.field == index.key {
        index.key_kind
    } else {
        index.field(&filter.field).map_or(laravel::search::Kind::Id, |field| field.kind)
    };
    let path = exact_field(options, &filter.field, kind);
    let value = &filter.value;
    match (filter.operator, value) {
        (Operator::Eq, Value::Null) => (false, json!({ "exists": { "field": path } })),
        (Operator::Ne, Value::Null) => (true, json!({ "exists": { "field": path } })),
        (Operator::Eq, _) => (true, json!({ "term": { path: value } })),
        (Operator::Ne, _) => (false, json!({ "term": { path: value } })),
        (Operator::Lt, _) => (true, json!({ "range": { path: { "lt": value } } })),
        (Operator::Le, _) => (true, json!({ "range": { path: { "lte": value } } })),
        (Operator::Gt, _) => (true, json!({ "range": { path: { "gt": value } } })),
        (Operator::Ge, _) => (true, json!({ "range": { path: { "gte": value } } })),
        (Operator::In, _) => (true, json!({ "terms": { path: value } })),
        (Operator::NotIn, _) => (false, json!({ "terms": { path: value } })),
        _ => (true, json!({ "match_all": {} })),
    }
}

/// The builder that a Laravel search maps to: terms and rules, the filters as `wheres`, the sorts as `orders`, the
/// window, and the options' extra clauses.
///
/// # Errors
///
/// [`Error::Config`] when the options name a rule that is not registered.
pub fn builder_for(
    index: &Index,
    options: &IndexOptions,
    config: &ElasticsearchConfig,
    search: &Search,
    spec: &Spec,
) -> Result<SearchBuilder> {
    let mut builder = SearchBuilder::new(search.terms.trim(), config.soft_delete);
    if spec.only_trashed {
        builder = builder.only_trashed();
    } else if spec.with_trashed {
        builder = builder.with_trashed();
    }
    for filter in &search.filters {
        let (must, clause) = filter_clause(index, options, filter);
        if must {
            builder.filter.must.push(clause);
        } else {
            builder.filter.must_not.push(clause);
        }
    }
    builder.filter.must.extend(spec.must.iter().cloned());
    builder.filter.must_not.extend(spec.must_not.iter().cloned());
    for Sort { field, descending } in &search.sort {
        let kind = if *field == index.key {
            index.key_kind
        } else {
            index.field(field).map_or(laravel::search::Kind::Id, |found| found.kind)
        };
        builder.filter =
            builder.filter.order_by(&exact_field(options, field, kind), if *descending { "desc" } else { "asc" });
    }
    builder.filter.orders.extend(spec.orders.iter().cloned());
    builder.filter.select = spec.select.clone();
    builder.filter.collapse.clone_from(&spec.collapse);
    builder.filter.min_score = spec.min_score;
    builder.filter.offset = (search.offset > 0).then_some(search.offset);
    builder.filter.limit = Some(search.limit.unwrap_or(1000));
    for name in &spec.rules {
        let rule = config.rules.get(name).ok_or_else(|| {
            Error::Config(format!("the search option names the rule `{name}`, which is not registered"))
        })?;
        builder.rules.push(rule.clone());
    }

    Ok(builder)
}

/// The default rule of an index: the weighted text fields when the model marks some, else the PHP default.
#[must_use]
pub fn default_rules(index: &Index, options: &IndexOptions, config: &ElasticsearchConfig) -> Vec<Rule> {
    if !options.rules.is_empty() {
        return options.rules.clone();
    }
    let mut fields: Vec<_> = index.fields.iter().filter(|field| field.text.is_some()).collect();
    if fields.is_empty() {
        return Vec::new();
    }
    fields.sort_by_key(|field| std::cmp::Reverse(field.weight));
    let fields = fields
        .into_iter()
        .map(|field| {
            let name = field_name(options, field.name);
            if field.weight > 1 { format!("{name}^{}", field.weight) } else { name }
        })
        .collect();
    let mode: QueryMode = options.query_mode.unwrap_or(config.query_mode);

    vec![Rule::new(WeightedRule { fields, mode })]
}
