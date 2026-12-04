//! An Elasticsearch search engine for Laravel for Rust.
//!
//! The crate adds the `elasticsearch` driver to `laravel::search`. It follows the Laravel for Rust engines
//! (Meilisearch, Typesense) for configuration and behaviour, and the PHP `scout-elasticsearch-driver` for the
//! Elasticsearch side: payloads, indexers, rules, builders, write aliases, and index management. See the `docs`
//! folder for installation, configuration and how to read indexes that a PHP application maintains.
//!
//! ```ignore
//! use laravel::Application;
//! use laravel_search_elasticsearch::ElasticsearchServiceProvider;
//!
//! Application::configure().with_providers(|providers| {
//!     providers.add(ElasticsearchServiceProvider);
//! });
//! ```
//!
//! Then set `SEARCH_ENGINE=elasticsearch` and `ELASTICSEARCH_HOST=http://localhost:9200`.

pub mod builder;
pub mod client;
pub mod config;
pub mod engine;
pub mod error;
pub mod highlight;
pub mod indexer;
pub mod mapping;
pub mod payload;
pub mod provider;
pub mod rule;
pub mod search;

pub use builder::{FilterBuilder, OPTIONS_KEY, QueryBuilder, SearchBuilder};
pub use client::ElasticClient;
pub use config::{ElasticsearchConfig, FieldOptions, Host, IndexOptions};
pub use engine::ElasticEngine;
pub use error::{Error, Result};
pub use highlight::Highlight;
pub use indexer::{BulkIndexer, IndexedDocument, IndexerKind, IndexerOptions, SingleIndexer};
pub use payload::{DocumentPayload, IndexPayload, IndexTarget, RawPayload, TypePayload};
pub use provider::{DRIVER, ElasticsearchServiceProvider, extend};
pub use rule::{DefaultRule, QueryMode, Rule, SearchRule, WeightedRule};
pub use search::{BuildOptions, build_search_query_payload_collection};
