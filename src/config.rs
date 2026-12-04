//! Configuration: hosts, timeouts, the PHP `scout_elastic` options, and per-index options.
//!
//! Environment variables use the framework engines' style (`ELASTICSEARCH_HOST`, `ELASTICSEARCH_PORT`, ...). The PHP
//! app's names are read as fallbacks: see `docs/configuration.md`.

use std::collections::HashMap;
use std::fmt;
use std::time::Duration;

use laravel::config::Env;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::indexer::{IndexerKind, IndexerOptions};
use crate::rule::{QueryMode, Rule};

/// One Elasticsearch node, as an entry of the PHP `hosts` array.
#[derive(Clone, PartialEq, Eq)]
pub struct Host {
    /// `http` or `https`.
    pub scheme: String,
    /// The host name or address.
    pub host: String,
    /// The port, `9200` when `None`.
    pub port: Option<u16>,
    /// A path prefix, for a node behind a proxy, such as `/es`.
    pub path: String,
    /// The basic-auth user.
    pub user: Option<String>,
    /// The basic-auth password.
    pub pass: Option<String>,
}

impl Host {
    /// A plain `http` host on port 9200.
    #[must_use]
    pub fn new(host: impl Into<String>) -> Self {
        Self { scheme: "http".to_owned(), host: host.into(), port: None, path: String::new(), user: None, pass: None }
    }

    /// Parse `scheme://[user:pass@]host[:port][/path]`.
    ///
    /// # Errors
    ///
    /// Fails when the text has no host or a port that is not a number.
    pub fn parse(url: &str) -> Result<Self> {
        let (scheme, rest) = url.split_once("://").unwrap_or(("http", url));
        let (authority, path) = match rest.find('/') {
            Some(position) => (&rest[..position], rest[position..].trim_end_matches('/')),
            None => (rest, ""),
        };
        let (credentials, hostport) = match authority.rsplit_once('@') {
            Some((credentials, hostport)) => (Some(credentials), hostport),
            None => (None, authority),
        };
        let (host, port) = match hostport.rsplit_once(':') {
            Some((host, port)) if !host.ends_with(']') || hostport.starts_with('[') => {
                let port = port
                    .parse::<u16>()
                    .map_err(|_| Error::Config(format!("`{port}` is not a port in the Elasticsearch host `{url}`")))?;
                (host, Some(port))
            }
            _ => (hostport, None),
        };
        if host.is_empty() {
            return Err(Error::Config(format!("the Elasticsearch host `{url}` has no host name")));
        }
        let (user, pass) = match credentials.map(|text| text.split_once(':').unwrap_or((text, ""))) {
            Some((user, pass)) => (Some(user.to_owned()), Some(pass.to_owned())),
            None => (None, None),
        };

        Ok(Self { scheme: scheme.to_owned(), host: host.to_owned(), port, path: path.to_owned(), user, pass })
    }

    /// The node's base URL without credentials, such as `http://localhost:9200`.
    #[must_use]
    pub fn base_url(&self) -> String {
        format!("{}://{}:{}{}", self.scheme, self.host, self.port.unwrap_or(9200), self.path.trim_end_matches('/'))
    }
}

impl fmt::Debug for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Host")
            .field("url", &self.base_url())
            .field("user", &self.user)
            .field("pass", &self.pass.as_ref().map(|_| "[redacted]"))
            .finish()
    }
}

/// Elasticsearch settings of one index, keyed by the index name Laravel computes (with `SEARCH_PREFIX`).
///
/// Everything is optional: an index without options is created, written and searched under its own name.
#[derive(Debug, Clone, Default)]
pub struct IndexOptions {
    /// The index or alias that searches read, such as `products_v2` or `products_master,products_v2`.
    pub read: Option<String>,
    /// The index or alias that writes use.
    pub write: Option<String>,
    /// A `Migratable` index: writes go to the `<name>_write` alias, which `sync_index` creates.
    pub write_alias: bool,
    /// Index settings (`IndexConfigurator::$settings`), such as `number_of_shards` and `analysis`.
    pub settings: Option<Value>,
    /// A mapping merged over the one derived from the model's `#[search]` marks (`Model::$mapping`).
    pub mapping: Option<Value>,
    /// The index belongs to another application: `sync_index` does nothing, `flush` and `delete_index` are refused.
    pub external: bool,
    /// An external index that Rust may write documents to too.
    pub writable: bool,
    /// The mapping type name sent when `use_types` is on (`searchableAs()`); the index name by default.
    pub type_name: Option<String>,
    /// How each marked field maps to Elasticsearch.
    pub fields: HashMap<String, FieldOptions>,
    /// The column whose value marks a soft-deleted row; a non-null value writes `__soft_deleted: 1`.
    pub trashed_field: Option<String>,
    /// Rules, tried in order, instead of the default query (`Model::$searchRules`).
    pub rules: Vec<Rule>,
    /// How the weighted default query matches the terms.
    pub query_mode: Option<QueryMode>,
}

impl IndexOptions {
    /// Options for an index with the PHP defaults.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// An index built and written by another application, which this one only reads.
    #[must_use]
    pub fn external() -> Self {
        Self { external: true, ..Self::default() }
    }

    /// Search this index or alias instead of the model's.
    #[must_use]
    pub fn read(mut self, name: impl Into<String>) -> Self {
        self.read = Some(name.into());
        self
    }

    /// Write to this index or alias instead of the model's.
    #[must_use]
    pub fn write(mut self, name: impl Into<String>) -> Self {
        self.write = Some(name.into());
        self
    }

    /// Use the `<name>_write` alias for writes, as a `Migratable` configurator does.
    #[must_use]
    pub const fn write_alias(mut self) -> Self {
        self.write_alias = true;
        self
    }

    /// Set the index settings.
    #[must_use]
    pub fn settings(mut self, settings: Value) -> Self {
        self.settings = Some(settings);
        self
    }

    /// Merge a mapping over the derived one.
    #[must_use]
    pub fn mapping(mut self, mapping: Value) -> Self {
        self.mapping = Some(mapping);
        self
    }

    /// Allow document writes to an external index.
    #[must_use]
    pub const fn writable(mut self) -> Self {
        self.writable = true;
        self
    }

    /// Set the mapping type name.
    #[must_use]
    pub fn type_name(mut self, name: impl Into<String>) -> Self {
        self.type_name = Some(name.into());
        self
    }

    /// Describe how a marked field maps to Elasticsearch.
    #[must_use]
    pub fn field(mut self, name: impl Into<String>, options: FieldOptions) -> Self {
        self.fields.insert(name.into(), options);
        self
    }

    /// Mark rows soft-deleted when this column is not null.
    #[must_use]
    pub fn trashed_field(mut self, name: impl Into<String>) -> Self {
        self.trashed_field = Some(name.into());
        self
    }

    /// Add a search rule.
    #[must_use]
    pub fn rule(mut self, rule: Rule) -> Self {
        self.rules.push(rule);
        self
    }

    /// Choose how the weighted default query matches.
    #[must_use]
    pub const fn query_mode(mut self, mode: QueryMode) -> Self {
        self.query_mode = Some(mode);
        self
    }
}

/// How one marked field maps to Elasticsearch. The defaults follow the field's Rust type (see `docs/index-mapping.md`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FieldOptions {
    /// The Elasticsearch field name when it differs from the column.
    pub name: Option<String>,
    /// The field used for filters and sorts. The default is `<name>.keyword` for text and `<name>` otherwise.
    pub exact: Option<String>,
    /// The mapping of the field (replaces the derived one).
    pub mapping: Option<Value>,
}

impl FieldOptions {
    /// A text field mapped as a plain `keyword` (no `.keyword` sub-field), as PHP mappings often declare ids, slugs or
    /// codes: filters and sorts use the field itself.
    #[must_use]
    pub fn keyword() -> Self {
        Self { name: None, exact: None, mapping: Some(serde_json::json!({ "type": "keyword" })) }.exact_is_name()
    }

    fn exact_is_name(mut self) -> Self {
        self.exact = Some(String::new());
        self
    }

    /// The Elasticsearch name of the field.
    #[must_use]
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// The field that filters and sorts use.
    #[must_use]
    pub fn exact(mut self, name: impl Into<String>) -> Self {
        self.exact = Some(name.into());
        self
    }

    /// Replace the derived mapping of the field.
    #[must_use]
    pub fn mapping(mut self, mapping: Value) -> Self {
        self.mapping = Some(mapping);
        self
    }
}

/// The Elasticsearch engine's configuration section.
#[derive(Debug, Clone)]
pub struct ElasticsearchConfig {
    /// The nodes. Requests rotate over them and fail over on connection errors.
    pub hosts: Vec<Host>,
    /// `Authorization: ApiKey ..` for every node without its own basic-auth credentials.
    pub api_key: Option<String>,
    /// Per-request timeout (`scout_elastic.timeout`, 15 s).
    pub timeout: Duration,
    /// Connect timeout (`scout_elastic.connect_timeout`, 2 s).
    pub connect_timeout: Duration,
    /// How long a failed node is skipped.
    pub dead_window: Duration,
    /// Attempts for a request that Elasticsearch answers with `429` or `503` (1 = no retry).
    pub retries: u32,
    /// `scout_elastic.update_mapping`: put the mapping once per index and process before the first write.
    pub update_mapping: bool,
    /// `scout_elastic.indexer`.
    pub indexer: IndexerKind,
    /// `scout_elastic.document_refresh`: `true`, `wait_for`, or none.
    pub document_refresh: Option<String>,
    /// `scout.soft_delete`.
    pub soft_delete: bool,
    /// Send the mapping type in paths (`/index/type/_doc`), as the PHP client does. Off: typeless, valid on 7.x and 8.x.
    pub use_types: bool,
    /// Documents per bulk request.
    pub bulk_documents: usize,
    /// Bytes per bulk request (a request is cut before it passes this).
    pub bulk_bytes: usize,
    /// How the weighted default query matches the terms.
    pub query_mode: QueryMode,
    /// Per-index options by the index name Laravel computes.
    pub indexes: HashMap<String, IndexOptions>,
    /// Named rules a search can pick with `{"rules": ["name"]}` in its options.
    pub rules: HashMap<String, Rule>,
}

impl Default for ElasticsearchConfig {
    fn default() -> Self {
        Self {
            hosts: vec![Host::new("localhost")],
            api_key: None,
            timeout: Duration::from_secs(15),
            connect_timeout: Duration::from_secs(2),
            dead_window: Duration::from_secs(30),
            retries: 3,
            update_mapping: true,
            indexer: IndexerKind::Bulk,
            document_refresh: None,
            soft_delete: false,
            use_types: false,
            bulk_documents: 1000,
            bulk_bytes: 5 * 1024 * 1024,
            query_mode: QueryMode::QueryString,
            indexes: HashMap::new(),
            rules: HashMap::new(),
        }
    }
}

/// The first of `names` that the environment sets.
fn first<T>(env: &Env, names: &[&str]) -> Option<T>
where
    T: std::str::FromStr,
    T::Err: fmt::Display,
{
    names.iter().find_map(|name| env.get::<T>(name))
}

impl ElasticsearchConfig {
    /// Read the settings from the environment. See `docs/configuration.md` for every variable and the PHP name that
    /// each one replaces.
    #[must_use]
    pub fn from_env(env: &Env) -> Self {
        let defaults = Self::default();
        let mut hosts = Vec::new();
        if let Some(list) = first::<String>(env, &["ELASTICSEARCH_HOSTS"]) {
            for url in list.split(',').map(str::trim).filter(|url| !url.is_empty()) {
                if let Ok(host) = Host::parse(url) {
                    hosts.push(host);
                }
            }
        }
        if hosts.is_empty() {
            for prefix in ["ELASTICSEARCH", "ELASTICSEARCH2"] {
                // The PHP app spells the variables `ELATICSEARCH_*`; both are read.
                let legacy = prefix.replacen("ELAST", "ELAT", 1);
                let name = |suffix: &str| [format!("{prefix}_{suffix}"), format!("{legacy}_{suffix}")];
                let read = |suffix: &str| {
                    let names = name(suffix);
                    first::<String>(env, &[names[0].as_str(), names[1].as_str()])
                };
                let Some(host) = read("HOST") else { continue };
                hosts.push(Host {
                    scheme: read("SCHEME").or_else(|| read("PROTOCOL")).unwrap_or_else(|| "http".to_owned()),
                    host,
                    port: read("PORT").and_then(|port| port.parse().ok()),
                    path: read("PATH").unwrap_or_default().trim_end_matches('/').to_owned(),
                    user: read("USER"),
                    pass: read("PASS").or_else(|| read("PASSWORD")),
                });
            }
        }
        if hosts.is_empty() {
            hosts = defaults.hosts.clone();
        }
        let seconds = |names: &[&str], default: Duration| {
            first::<f64>(env, names).map_or(default, |value| Duration::from_secs_f64(value.max(0.0)))
        };
        let refresh = first::<String>(env, &["ELASTICSEARCH_DOCUMENT_REFRESH", "SCOUT_ELASTIC_DOCUMENT_REFRESH"])
            .filter(|value| !matches!(value.to_ascii_lowercase().as_str(), "false" | "0" | "off" | "no"));

        Self {
            hosts,
            api_key: first(env, &["ELASTICSEARCH_API_KEY"]),
            timeout: seconds(&["ELASTICSEARCH_TIMEOUT", "ES_TIMEOUT"], defaults.timeout),
            connect_timeout: seconds(
                &["ELASTICSEARCH_CONNECT_TIMEOUT", "ES_CONNECT_TIMEOUT"],
                defaults.connect_timeout,
            ),
            update_mapping: first(env, &["ELASTICSEARCH_UPDATE_MAPPING", "SCOUT_ELASTIC_UPDATE_MAPPING"])
                .unwrap_or(defaults.update_mapping),
            indexer: first::<String>(env, &["ELASTICSEARCH_INDEXER", "SCOUT_ELASTIC_INDEXER"])
                .and_then(|name| IndexerKind::parse(&name))
                .unwrap_or(defaults.indexer),
            document_refresh: refresh,
            soft_delete: first(env, &["ELASTICSEARCH_SOFT_DELETE", "SCOUT_SOFT_DELETE"]).unwrap_or(false),
            use_types: first(env, &["ELASTICSEARCH_USE_TYPES"]).unwrap_or(false),
            retries: first(env, &["ELASTICSEARCH_RETRIES"]).unwrap_or(defaults.retries),
            query_mode: first::<String>(env, &["ELASTICSEARCH_QUERY_MODE"])
                .and_then(|mode| QueryMode::parse(&mode))
                .unwrap_or_default(),
            ..defaults
        }
    }

    /// Add options for an index, by the name Laravel computes (`SEARCH_PREFIX` + the model's index name).
    #[must_use]
    pub fn index(mut self, name: impl Into<String>, options: IndexOptions) -> Self {
        self.indexes.insert(name.into(), options);
        self
    }

    /// Register a named rule.
    #[must_use]
    pub fn named_rule(mut self, name: impl Into<String>, rule: Rule) -> Self {
        self.rules.insert(name.into(), rule);
        self
    }

    /// The options of an index; the defaults when it has none.
    #[must_use]
    pub fn options_for(&self, name: &str) -> IndexOptions {
        self.indexes.get(name).cloned().unwrap_or_default()
    }

    /// The `scout_elastic.document_refresh` value as the indexers take it.
    #[must_use]
    pub fn indexer_options(&self) -> IndexerOptions {
        IndexerOptions {
            soft_delete: self.soft_delete,
            document_refresh: self.document_refresh.clone().map_or(Value::Null, |value| match value.as_str() {
                "true" | "1" | "on" | "yes" => Value::Bool(true),
                other => Value::String(other.to_owned()),
            }),
        }
    }
}
