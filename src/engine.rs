//! The Elasticsearch engine.

use std::collections::HashSet;
use std::sync::Arc;

use laravel::search::{Document, Engine, Hits, Index, Kind, Ranking, Search};
use serde_json::{Map, Value, json};
use tokio::sync::Mutex;

use crate::builder::QueryBuilder;
use crate::client::{Body, ElasticClient, Method, Reply, Request, encode, encode_index};
use crate::config::{ElasticsearchConfig, IndexOptions};
use crate::error::{Error, Result};
use crate::indexer::{IndexedDocument, IndexerKind};
use crate::mapping::{SOFT_DELETE_FIELD, derive_mapping, field_name, flatten_settings, settings_to_change};
use crate::payload::IndexTarget;
use crate::search::{BuildOptions, Spec, build_search_query_payload_collection, builder_for, default_rules};

/// Laravel's search engine for Elasticsearch.
///
/// Register it with [`ElasticsearchServiceProvider`](crate::ElasticsearchServiceProvider), or build one with
/// [`ElasticEngine::new`] for scripts and tests; the methods of `ElasticEngine` that are not part of
/// `laravel::search::Engine` (`count`, `search_raw`, ...) are the PHP engine's extras.
#[derive(Debug)]
pub struct ElasticEngine {
    config: Arc<ElasticsearchConfig>,
    client: ElasticClient,
    ensured: Mutex<HashSet<String>>,
}

impl ElasticEngine {
    /// An engine for the configuration.
    #[must_use]
    pub fn new(config: ElasticsearchConfig) -> Self {
        Self { client: ElasticClient::new(&config), config: Arc::new(config), ensured: Mutex::new(HashSet::new()) }
    }

    /// The client, for requests the engine does not wrap.
    #[must_use]
    pub const fn client(&self) -> &ElasticClient {
        &self.client
    }

    /// The configuration.
    #[must_use]
    pub fn config(&self) -> &ElasticsearchConfig {
        &self.config
    }

    fn target(&self, index: &Index, options: &IndexOptions) -> IndexTarget {
        let name = options.read.clone().unwrap_or_else(|| index.name.clone());
        let write_alias = if let Some(write) = &options.write {
            Some(write.clone())
        } else if options.write_alias {
            Some(format!("{}_write", index.name))
        } else {
            None
        };
        IndexTarget { name, write_alias }
    }

    fn type_name(index: &Index, options: &IndexOptions) -> String {
        options.type_name.clone().unwrap_or_else(|| index.name.clone())
    }

    fn refuse_external(index: &str, options: &IndexOptions, operation: &'static str) -> Result<()> {
        if options.external {
            return Err(Error::ExternallyManaged { index: index.to_owned(), operation });
        }
        Ok(())
    }

    fn writable(index: &Index, options: &IndexOptions, operation: &'static str) -> Result<()> {
        if options.external && !options.writable {
            return Err(Error::ExternallyManaged { index: index.name.clone(), operation });
        }
        Ok(())
    }

    /// Turn the payload the PHP indexers build into a request.
    fn request_for(&self, operation: &'static str, payload: &Value) -> Result<Vec<Request>> {
        let index = payload["index"].as_str().unwrap_or_default();
        let mut path = format!("/{}", encode_index(index));
        let typed = self.config.use_types && payload.get("type").is_some_and(Value::is_string);
        let type_name = payload["type"].as_str().unwrap_or("_doc");
        let mut request;
        match operation {
            "bulk" => {
                if typed {
                    path.push_str(&format!("/{}", encode(type_name)));
                }
                request = Request::new("bulk", Method::Post, format!("{path}/_bulk"));
                let lines: Vec<String> = payload["body"]
                    .as_array()
                    .map(|items| items.iter().map(Value::to_string).collect())
                    .unwrap_or_default();
                let mut ndjson = lines.join("\n");
                ndjson.push('\n');
                request.body = Body::Ndjson(ndjson);
            }
            "index" => {
                let id = key_text(&payload["id"]);
                if typed {
                    path.push_str(&format!("/{}/{}", encode(type_name), encode(&id)));
                } else {
                    path.push_str(&format!("/_doc/{}", encode(&id)));
                }
                request = Request::new("index", Method::Put, path).json(payload["body"].clone());
            }
            "delete" => {
                let id = key_text(&payload["id"]);
                if typed {
                    path.push_str(&format!("/{}/{}", encode(type_name), encode(&id)));
                } else {
                    path.push_str(&format!("/_doc/{}", encode(&id)));
                }
                request = Request::new("delete", Method::Delete, path);
            }
            other => return Err(Error::Payload(format!("unknown operation `{other}`"))),
        }
        if let Some(refresh) = payload.get("refresh") {
            request = request.query("refresh", key_text(refresh));
        }
        if let Some(ignore) = payload.pointer("/client/ignore").and_then(Value::as_u64) {
            request = request.ignoring(&[u16::try_from(ignore).unwrap_or(404)]);
        }

        Ok(vec![request])
    }

    async fn send_payloads(&self, operation: &'static str, index: &str, payloads: Vec<Value>) -> Result<()> {
        for payload in payloads {
            for request in self.request_for(operation, &payload)? {
                let reply = self.client.send(request).await?;
                if operation == "bulk" {
                    check_bulk(index, &reply)?;
                }
            }
        }
        Ok(())
    }

    async fn exists(&self, name: &str) -> Result<bool> {
        let reply = self
            .client
            .send(Request::new("exists", Method::Head, format!("/{}", encode_index(name))).ignoring(&[404]))
            .await?;
        Ok(reply.ok())
    }

    /// Create the index when missing, then put the mapping once per process (`update_mapping`).
    async fn ensure_index(&self, index: &Index, options: &IndexOptions) -> Result<()> {
        let mut ensured = self.ensured.lock().await;
        if ensured.contains(&index.name) {
            return Ok(());
        }
        self.create_or_update(index, options, self.config.update_mapping).await?;
        ensured.insert(index.name.clone());
        Ok(())
    }

    async fn create_or_update(&self, index: &Index, options: &IndexOptions, update_mapping: bool) -> Result<()> {
        let name = options.read.clone().unwrap_or_else(|| index.name.clone());
        let mapping = derive_mapping(index, options, self.config.soft_delete);
        if !self.exists(&name).await? {
            let mut body = Map::new();
            if let Some(settings) = options.settings.as_ref().filter(|settings| !settings.is_null()) {
                body.insert("settings".into(), settings.clone());
            }
            body.insert("mappings".into(), mapping.clone());
            let created = self
                .client
                .send(
                    Request::new("create_index", Method::Put, format!("/{}", encode(&name)))
                        .json(Value::Object(body))
                        .ignoring(&[400]),
                )
                .await?;
            // Another process creating the index first is fine.
            if !created.ok()
                && created.body.pointer("/error/type").and_then(Value::as_str)
                    != Some("resource_already_exists_exception")
            {
                return Err(status_error("create_index", &created));
            }
            if options.write_alias {
                self.ensure_write_alias(&name, &format!("{}_write", index.name)).await?;
            }
            return Ok(());
        }
        if update_mapping {
            let target = options
                .write
                .clone()
                .unwrap_or_else(|| if options.write_alias { format!("{}_write", index.name) } else { name.clone() });
            let target = if self.exists(&target).await? { target } else { name.clone() };
            self.client
                .send(Request::new("put_mapping", Method::Put, format!("/{}/_mapping", encode(&target))).json(mapping))
                .await?;
        }
        if let Some(settings) = options.settings.as_ref().filter(|settings| !settings.is_null()) {
            self.update_settings(&name, settings).await?;
        }
        if options.write_alias {
            self.ensure_write_alias(&name, &format!("{}_write", index.name)).await?;
        }

        Ok(())
    }

    async fn ensure_write_alias(&self, index: &str, alias: &str) -> Result<()> {
        let existing = self
            .client
            .send(Request::new("exists_alias", Method::Head, format!("/_alias/{}", encode(alias))).ignoring(&[404]))
            .await?;
        if !existing.ok() {
            self.client
                .send(Request::new("put_alias", Method::Put, format!("/{}/_alias/{}", encode(index), encode(alias))))
                .await?;
        }
        Ok(())
    }

    /// `elastic:update-index`: close, put the settings that differ, open (reopen on error).
    async fn update_settings(&self, name: &str, wanted: &Value) -> Result<()> {
        let live = self
            .client
            .send(
                Request::new("get_settings", Method::Get, format!("/{}/_settings", encode_index(name)))
                    .query("flat_settings", "true"),
            )
            .await?;
        let wanted = flatten_settings(wanted);
        let mut change = std::collections::BTreeMap::new();
        for entry in live.body.as_object().into_iter().flat_map(Map::values) {
            let current: std::collections::BTreeMap<String, Value> = entry["settings"]
                .as_object()
                .map(|settings| settings.iter().map(|(key, value)| (key.clone(), value.clone())).collect())
                .unwrap_or_default();
            change.extend(settings_to_change(&wanted, &current));
        }
        if change.is_empty() {
            return Ok(());
        }
        let path = format!("/{}", encode_index(name));
        self.client.send(Request::new("close", Method::Post, format!("{path}/_close"))).await?;
        let put = self
            .client
            .send(
                Request::new("put_settings", Method::Put, format!("{path}/_settings"))
                    .json(Value::Object(change.into_iter().collect())),
            )
            .await;
        let open = self.client.send(Request::new("open", Method::Post, format!("{path}/_open"))).await;
        put?;
        open?;
        Ok(())
    }

    /// `ElasticEngine::count`: how many documents match, from `_count`.
    ///
    /// # Errors
    ///
    /// Elasticsearch or transport errors.
    pub async fn count(
        &self,
        target: &IndexTarget,
        type_name: &str,
        builder: &dyn QueryBuilder,
        model_rules: &[crate::Rule],
    ) -> Result<u64> {
        let options = BuildOptions { highlight: false, ..BuildOptions::default() };
        let mut count = 0;
        for payload in build_search_query_payload_collection(target, type_name, builder, model_rules, options)? {
            let mut body = payload["body"].clone();
            if let Some(fields) = body.as_object_mut() {
                // `_count` takes only a query.
                fields.retain(|key, _| key == "query");
            }
            let reply = self
                .client
                .send(
                    Request::new("count", Method::Post, format!("/{}/_count", encode_index(&target.name)))
                        .json(body)
                        .ignoring(&[404]),
                )
                .await?;
            count = reply.body["count"].as_u64().unwrap_or(0);
            if count > 0 {
                break;
            }
        }
        Ok(count)
    }

    /// `ElasticEngine::searchRaw`: send a body to `_search` as it is.
    ///
    /// # Errors
    ///
    /// Elasticsearch or transport errors.
    pub async fn search_raw(&self, target: &IndexTarget, body: Value) -> Result<Value> {
        Ok(self
            .client
            .send(Request::new("search", Method::Post, format!("/{}/_search", encode_index(&target.name))).json(body))
            .await?
            .body)
    }

    /// `ElasticEngine::mapIds`: the `_id` of every hit.
    #[must_use]
    pub fn map_ids(results: &Value) -> Vec<Value> {
        results["hits"]["hits"]
            .as_array()
            .map(|hits| hits.iter().map(|hit| hit["_id"].clone()).collect())
            .unwrap_or_default()
    }

    /// `ElasticEngine::getTotalCount`: `hits.total.value`, or `hits.total` for a plain number.
    #[must_use]
    pub fn get_total_count(results: &Value) -> u64 {
        let total = &results["hits"]["total"];
        total["value"].as_u64().or_else(|| total.as_u64()).unwrap_or(0)
    }

    fn documents(&self, index: &Index, options: &IndexOptions, documents: &[Document]) -> Vec<IndexedDocument> {
        documents
            .iter()
            .map(|document| {
                let mut data = Map::new();
                for (column, value) in &document.fields {
                    data.insert(field_name(options, column), value.clone());
                }
                data.insert(field_name(options, index.key), document.key.clone());
                let trashed = options
                    .trashed_field
                    .as_ref()
                    .is_some_and(|column| document.fields.get(column).is_some_and(|value| !value.is_null()));
                IndexedDocument { key: document.key.clone(), data, trashed }
            })
            .collect()
    }
}

fn key_text(key: &Value) -> String {
    match key {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn status_error(operation: &str, reply: &Reply) -> Error {
    Error::Status {
        status: reply.status,
        operation: operation.to_owned(),
        kind: reply.body.pointer("/error/type").and_then(Value::as_str).map(str::to_owned),
        reason: reply
            .body
            .pointer("/error/reason")
            .and_then(Value::as_str)
            .map_or_else(|| reply.body.to_string(), str::to_owned),
    }
}

/// A bulk response whose `errors` flag is set becomes a typed error. A `404` on a delete is not an error.
fn check_bulk(index: &str, reply: &Reply) -> Result<()> {
    if reply.body["errors"] != json!(true) {
        return Ok(());
    }
    let failed: Vec<&Value> = reply.body["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| {
            let action = item.as_object().and_then(|object| object.values().next());
            action.is_some_and(|action| action.get("error").is_some())
        })
        .collect();
    if failed.is_empty() {
        return Ok(());
    }

    Err(Error::Bulk { index: index.to_owned(), failed: failed.len(), first: failed[0].clone() })
}

/// A document as the bulk request measures it, for chunking by size.
fn chunk(documents: Vec<IndexedDocument>, max_documents: usize, max_bytes: usize) -> Vec<Vec<IndexedDocument>> {
    let mut chunks = Vec::new();
    let mut current = Vec::new();
    let mut bytes = 0;
    for document in documents {
        let size = Value::Object(document.data.clone()).to_string().len() + 64;
        if !current.is_empty() && (current.len() >= max_documents.max(1) || bytes + size > max_bytes) {
            chunks.push(std::mem::take(&mut current));
            bytes = 0;
        }
        bytes += size;
        current.push(document);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

impl Engine for ElasticEngine {
    async fn upsert(&self, index: &Index, documents: &[Document]) -> laravel::Result<()> {
        if documents.is_empty() {
            return Ok(());
        }
        let options = self.config.options_for(&index.name);
        Self::writable(index, &options, "upsert")?;
        if !options.external {
            self.ensure_index(index, &options).await?;
        }
        let target = self.target(index, &options);
        let type_name = Self::type_name(index, &options);
        let indexer_options = self.config.indexer_options();
        let indexed = self.documents(index, &options, documents);
        for part in chunk(indexed, self.config.bulk_documents, self.config.bulk_bytes) {
            let payloads = self.config.indexer.update(&target, &type_name, &part, &indexer_options)?;
            let name = target.write_alias.clone().unwrap_or_else(|| target.name.clone());
            let operation = if self.config.indexer == IndexerKind::Bulk { "bulk" } else { "index" };
            self.send_payloads(operation, &name, payloads).await?;
        }
        Ok(())
    }

    async fn delete(&self, index: &Index, keys: &[Value]) -> laravel::Result<()> {
        if keys.is_empty() {
            return Ok(());
        }
        let options = self.config.options_for(&index.name);
        Self::writable(index, &options, "delete")?;
        let target = self.target(index, &options);
        let type_name = Self::type_name(index, &options);
        let indexer_options = self.config.indexer_options();
        let documents: Vec<IndexedDocument> =
            keys.iter().map(|key| IndexedDocument::new(key.clone(), Map::new())).collect();
        for part in chunk(documents, self.config.bulk_documents, self.config.bulk_bytes) {
            let payloads = self.config.indexer.delete(&target, &type_name, &part, &indexer_options)?;
            // Deletes go to the write alias too: a `delete` through the read name is refused on a multi-index read.
            let payloads: Vec<Value> = match &target.write_alias {
                Some(alias) => payloads
                    .into_iter()
                    .map(|mut payload| {
                        payload["index"] = json!(alias);
                        payload
                    })
                    .collect(),
                None => payloads,
            };
            let operation = if self.config.indexer == IndexerKind::Bulk { "bulk" } else { "delete" };
            self.send_payloads(operation, &target.name, payloads).await?;
        }
        Ok(())
    }

    async fn search(&self, index: &Index, search: &Search) -> laravel::Result<Hits> {
        if !matches!(search.ranking, Ranking::Text) {
            return Err(Error::Unsupported(
                "the Elasticsearch engine runs text searches only: semantic and hybrid searches need a vector \
                 engine (Meilisearch, Typesense or Turbopuffer)"
                    .to_owned(),
            )
            .into());
        }
        let options = self.config.options_for(&index.name);
        let target = self.target(index, &options);
        let type_name = Self::type_name(index, &options);
        let spec = Spec::from_options(&search.options)?;
        let builder = builder_for(index, &options, &self.config, search, &spec)?;
        let rules = default_rules(index, &options, &self.config);
        let build = BuildOptions { highlight: spec.highlight, explain: spec.explain, profile: spec.profile };
        let payloads = if builder.query.is_empty() {
            build_search_query_payload_collection(&target, &type_name, &builder.filter, &rules, build)?
        } else {
            build_search_query_payload_collection(&target, &type_name, &builder, &rules, build)?
        };
        let key_json = |id: &Value| -> Value {
            match (index.key_kind, id) {
                (Kind::Integer, Value::String(text)) => {
                    text.parse::<i64>().map_or_else(|_| id.clone(), |number| json!(number))
                }
                _ => id.clone(),
            }
        };
        let mut last = Value::Null;
        let mut keys = Vec::new();
        let mut total = 0;
        for mut payload in payloads {
            let body =
                payload["body"].as_object_mut().ok_or_else(|| Error::Payload("search payload has no body".into()))?;
            if spec.select.is_empty() {
                // Laravel loads models by key; only `_id` is needed.
                body.insert("_source".into(), json!(false));
            }
            if !body.contains_key("sort") {
                body.insert("sort".into(), json!(["_score"]));
            }
            if let Some(sort) = body.get_mut("sort").and_then(Value::as_array_mut) {
                let has_key = sort.iter().any(|item| {
                    item.as_object().is_some_and(|object| object.contains_key(&field_name(&options, index.key)))
                });
                if !has_key {
                    // A stable order: ties break by key, newest first, as on the other engines.
                    let unmapped = if index.key_kind == Kind::Integer { "long" } else { "keyword" };
                    sort.push(
                        json!({ field_name(&options, index.key): { "order": "desc", "unmapped_type": unmapped } }),
                    );
                }
            }
            body.insert("track_total_hits".into(), json!(search.count));
            for (key, value) in &spec.body {
                body.insert(key.clone(), value.clone());
            }
            let sent = payload.clone();
            let mut request = Request::new("search", Method::Post, format!("/{}/_search", encode_index(&target.name)))
                .json(payload["body"].clone())
                .ignoring(&[404]);
            if self.config.use_types && payload["type"].is_string() {
                request.path = format!(
                    "/{}/{}/_search",
                    encode_index(&target.name),
                    encode(payload["type"].as_str().unwrap_or("_doc"))
                );
            }
            let reply = self.client.send(request).await?;
            if reply.status == 404 {
                // The index does not exist yet: no results, as on the other engines.
                last = Value::Null;
                continue;
            }
            let mut results = reply.body;
            keys = Self::map_ids(&results).iter().map(&key_json).collect();
            total = Self::get_total_count(&results);
            if let Some(fields) = results.as_object_mut() {
                fields.insert("_payload".into(), sent);
            }
            last = results;
            if total > 0 || (!search.count && !keys.is_empty()) {
                break;
            }
        }
        if !search.count || total == 0 {
            total = total.max(keys.len() as u64);
        }

        Ok(Hits::new(keys, total).raw(last))
    }

    async fn flush(&self, index: &Index) -> laravel::Result<()> {
        let options = self.config.options_for(&index.name);
        Self::refuse_external(&index.name, &options, "flush")?;
        let mut request = Request::new(
            "flush",
            Method::Post,
            format!("/{}/_delete_by_query", encode_index(&options.read.clone().unwrap_or_else(|| index.name.clone()))),
        )
        .query("conflicts", "proceed")
        .json(json!({ "query": { "match_all": {} } }))
        .ignoring(&[404]);
        if let Some(refresh) = &self.config.document_refresh {
            // `_delete_by_query` takes a boolean `refresh`: `wait_for` means refresh when done.
            let _ = refresh;
            request = request.query("refresh", "true");
        }
        self.client.send(request).await?;
        Ok(())
    }

    async fn sync_index(&self, index: &Index) -> laravel::Result<()> {
        let options = self.config.options_for(&index.name);
        if options.external {
            // `search:index` loops over every model: an external index is left alone, not an error.
            return Ok(());
        }
        self.create_or_update(index, &options, true).await?;
        self.ensured.lock().await.insert(index.name.clone());
        Ok(())
    }

    async fn delete_index(&self, name: &str) -> laravel::Result<bool> {
        for (key, options) in &self.config.indexes {
            if options.external && (key == name || options.read.as_deref() == Some(name)) {
                return Err(Error::ExternallyManaged { index: name.to_owned(), operation: "delete_index" }.into());
            }
        }
        if !self.exists(name).await? {
            return Ok(false);
        }
        self.client
            .send(Request::new("delete_index", Method::Delete, format!("/{}", encode(name))).ignoring(&[404]))
            .await?;
        self.ensured.lock().await.remove(name);
        let _ = SOFT_DELETE_FIELD;
        Ok(true)
    }
}
