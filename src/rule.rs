//! Search rules: `ScoutElastic\SearchRule` and the callable rules of `SearchBuilder::rule()`.

use std::fmt;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::builder::SearchBuilder;

/// A rule that turns the terms into the `bool` query (`body.query.bool`) and, optionally, a `highlight` payload.
pub trait SearchRule: Send + Sync {
    /// Whether the rule applies to the builder. A rule that does not apply is skipped.
    fn is_applicable(&self, _builder: &SearchBuilder) -> bool {
        true
    }

    /// The content of `body.query.bool`. The default is the PHP default rule
    /// (`SearchRule::buildQueryPayload`): `must: query_string: query`.
    fn build_query_payload(&self, builder: &SearchBuilder) -> Value {
        json!({ "must": { "query_string": { "query": builder.query } } })
    }

    /// The content of `body.highlight`, if any.
    fn build_highlight_payload(&self, _builder: &SearchBuilder) -> Option<Value> {
        None
    }
}

/// The PHP default rule: `query_string` over the index's default fields.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultRule;

impl SearchRule for DefaultRule {}

/// How [`WeightedRule`] matches the terms in the weighted text fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QueryMode {
    /// `query_string`, as the PHP default rule, restricted to the weighted fields. Users' `AND`, quotes and `field:`
    /// syntax work; a syntax error in the terms is a `400` from Elasticsearch.
    #[default]
    QueryString,
    /// `simple_query_string`: the same operators without syntax errors.
    SimpleQueryString,
    /// `multi_match` of the plain words, best fields.
    MultiMatch,
}

impl QueryMode {
    /// Parse `query_string`, `simple_query_string` or `multi_match`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "query_string" => Some(Self::QueryString),
            "simple_query_string" => Some(Self::SimpleQueryString),
            "multi_match" => Some(Self::MultiMatch),
            _ => None,
        }
    }
}

/// The default query for an index with weighted text fields: the PHP query shape with `fields: ["title^3", "body"]`.
#[derive(Debug, Clone, PartialEq)]
pub struct WeightedRule {
    /// Elasticsearch field names with their boost, such as `title^3`.
    pub fields: Vec<String>,
    /// The query type.
    pub mode: QueryMode,
}

impl SearchRule for WeightedRule {
    fn build_query_payload(&self, builder: &SearchBuilder) -> Value {
        let clause = match self.mode {
            QueryMode::QueryString => {
                json!({ "query_string": { "query": builder.query, "fields": self.fields } })
            }
            QueryMode::SimpleQueryString => {
                json!({ "simple_query_string": { "query": builder.query, "fields": self.fields } })
            }
            QueryMode::MultiMatch => {
                json!({ "multi_match": { "query": builder.query, "fields": self.fields } })
            }
        };
        json!({ "must": clause })
    }
}

/// A rule of a builder: a [`SearchRule`] or a callable that returns the `bool` query.
#[derive(Clone)]
pub enum Rule {
    /// A rule object.
    Rule(Arc<dyn SearchRule>),
    /// A callable rule, as `->rule(function (SearchBuilder $builder) { return [...]; })`.
    Callback(Arc<dyn Fn(&SearchBuilder) -> Value + Send + Sync>),
}

impl Rule {
    /// A rule object.
    #[must_use]
    pub fn new(rule: impl SearchRule + 'static) -> Self {
        Self::Rule(Arc::new(rule))
    }

    /// A callable rule.
    #[must_use]
    pub fn callback(callback: impl Fn(&SearchBuilder) -> Value + Send + Sync + 'static) -> Self {
        Self::Callback(Arc::new(callback))
    }
}

impl fmt::Debug for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rule(_) => f.write_str("Rule::Rule(..)"),
            Self::Callback(_) => f.write_str("Rule::Callback(..)"),
        }
    }
}
