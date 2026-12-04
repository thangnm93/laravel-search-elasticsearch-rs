//! `ScoutElastic\Indexers\SingleIndexer` and `BulkIndexer`: the payloads that write and delete documents.
//!
//! Each method returns the payloads the PHP indexer hands to the Elasticsearch client, so the engine and the tests see
//! the same arrays: `single` sends one `index` / `delete` call per document, `bulk` one `bulk` call.

use serde_json::{Map, Value, json};

use crate::error::Result;
use crate::payload::{DocumentPayload, IndexTarget, RawPayload, TypePayload, is_empty};

/// A model as an indexer sees it: the Scout key, `toSearchableArray()` and the trashed flag.
#[derive(Debug, Clone, PartialEq)]
pub struct IndexedDocument {
    /// `getScoutKey()`.
    pub key: Value,
    /// `toSearchableArray()`.
    pub data: Map<String, Value>,
    /// Whether the model is soft deleted (`trashed()`).
    pub trashed: bool,
}

impl IndexedDocument {
    /// A document that is not trashed.
    #[must_use]
    pub fn new(key: impl Into<Value>, data: Map<String, Value>) -> Self {
        Self { key: key.into(), data, trashed: false }
    }

    /// The same document, soft deleted.
    #[must_use]
    pub const fn trashed(mut self) -> Self {
        self.trashed = true;
        self
    }

    /// `array_merge(toSearchableArray(), scoutMetadata())` with the soft-delete metadata when enabled.
    fn body(&self, soft_delete: bool) -> Map<String, Value> {
        let mut data = self.data.clone();
        if soft_delete {
            data.insert("__soft_deleted".to_owned(), json!(i32::from(self.trashed)));
        }
        data
    }
}

/// The options both indexers read: `scout.soft_delete` and `scout_elastic.document_refresh`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IndexerOptions {
    /// `config('scout.soft_delete')`: add `__soft_deleted` to every document.
    pub soft_delete: bool,
    /// `config('scout_elastic.document_refresh')`: the `refresh` parameter, such as `true` or `wait_for`. An empty value
    /// sends none.
    pub document_refresh: Value,
}

impl IndexerOptions {
    fn refresh(&self, payload: RawPayload) -> RawPayload {
        if is_empty(&self.document_refresh) { payload } else { payload.set("refresh", self.document_refresh.clone()) }
    }
}

/// Which indexer `scout_elastic.indexer` selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IndexerKind {
    /// One request per document.
    Single,
    /// One bulk request (the Laravel for Rust engine receives batches, so this is the default).
    #[default]
    Bulk,
}

impl IndexerKind {
    /// Parse `single` or `bulk`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "single" => Some(Self::Single),
            "bulk" => Some(Self::Bulk),
            _ => None,
        }
    }

    /// The payloads that index `documents`, in the order they are sent.
    ///
    /// # Errors
    ///
    /// Fails when a document has a `null` key (single indexer) or the index has no write alias to use.
    pub fn update(
        self,
        target: &IndexTarget,
        type_name: &str,
        documents: &[IndexedDocument],
        options: &IndexerOptions,
    ) -> Result<Vec<Value>> {
        match self {
            Self::Single => SingleIndexer::update(target, type_name, documents, options),
            Self::Bulk => BulkIndexer::update(target, type_name, documents, options),
        }
    }

    /// The payloads that delete `documents`.
    ///
    /// # Errors
    ///
    /// Fails when a document has a `null` key (single indexer).
    pub fn delete(
        self,
        target: &IndexTarget,
        type_name: &str,
        documents: &[IndexedDocument],
        options: &IndexerOptions,
    ) -> Result<Vec<Value>> {
        match self {
            Self::Single => SingleIndexer::delete(target, type_name, documents, options),
            Self::Bulk => BulkIndexer::delete(target, type_name, documents, options),
        }
    }
}

/// `SingleIndexer`.
#[derive(Debug, Clone, Copy)]
pub struct SingleIndexer;

impl SingleIndexer {
    /// One `index` payload per document with a non-empty body.
    ///
    /// # Errors
    ///
    /// Fails when a key is `null`.
    pub fn update(
        target: &IndexTarget,
        type_name: &str,
        documents: &[IndexedDocument],
        options: &IndexerOptions,
    ) -> Result<Vec<Value>> {
        let mut payloads = Vec::new();
        for document in documents {
            let body = document.body(options.soft_delete);
            if body.is_empty() {
                continue;
            }
            let mut payload =
                DocumentPayload::new(target, type_name, document.key.clone())?.set("body", Value::Object(body));
            if target.write_alias.is_some() {
                payload = payload.use_alias(target, "write")?;
            }
            payloads.push(options.refresh(RawPayload::new().merge(&payload.to_value())).to_value());
        }
        Ok(payloads)
    }

    /// One `delete` payload per document, ignoring a `404`.
    ///
    /// # Errors
    ///
    /// Fails when a key is `null`.
    pub fn delete(
        target: &IndexTarget,
        type_name: &str,
        documents: &[IndexedDocument],
        options: &IndexerOptions,
    ) -> Result<Vec<Value>> {
        documents
            .iter()
            .map(|document| {
                let payload = DocumentPayload::new(target, type_name, document.key.clone())?;
                let raw = options.refresh(RawPayload::new().merge(&payload.to_value()));
                Ok(raw.set("client.ignore", 404).to_value())
            })
            .collect()
    }
}

/// `BulkIndexer`.
#[derive(Debug, Clone, Copy)]
pub struct BulkIndexer;

impl BulkIndexer {
    /// One `bulk` payload: `[{index: {_id}}, document, ...]`. Empty when no document has a body.
    ///
    /// # Errors
    ///
    /// Fails when the index has a write alias that cannot be used.
    pub fn update(
        target: &IndexTarget,
        type_name: &str,
        documents: &[IndexedDocument],
        options: &IndexerOptions,
    ) -> Result<Vec<Value>> {
        let mut payload = TypePayload::new(target, type_name);
        if target.write_alias.is_some() {
            payload = payload.use_alias(target, "write")?;
        }
        let mut sent = false;
        for document in documents {
            let body = document.body(options.soft_delete);
            if body.is_empty() {
                continue;
            }
            sent = true;
            payload = payload.add("body", json!({ "index": { "_id": document.key } })).add("body", Value::Object(body));
        }
        if !sent {
            return Ok(Vec::new());
        }

        Ok(vec![options.refresh(RawPayload::new().merge(&payload.to_value())).to_value()])
    }

    /// One `bulk` payload of `{delete: {_id}}` actions, ignoring a `404`.
    ///
    /// # Errors
    ///
    /// Never fails today; keeps the signature of the single indexer.
    pub fn delete(
        target: &IndexTarget,
        type_name: &str,
        documents: &[IndexedDocument],
        options: &IndexerOptions,
    ) -> Result<Vec<Value>> {
        if documents.is_empty() {
            return Ok(Vec::new());
        }
        let mut payload = TypePayload::new(target, type_name);
        for document in documents {
            payload = payload.add("body", json!({ "delete": { "_id": document.key } }));
        }
        let raw = options.refresh(RawPayload::new().merge(&payload.to_value()));
        Ok(vec![raw.set("client.ignore", 404).to_value()])
    }
}

impl RawPayload {
    /// A raw payload with every top-level key of `value` (the typed payloads protect their keys, so the indexers copy
    /// them into a raw payload to add `refresh` and `client.ignore`).
    pub(crate) fn merge(mut self, value: &Value) -> Self {
        if let Value::Object(fields) = value {
            for (key, item) in fields {
                self = self.set(key, item.clone());
            }
        }
        self
    }
}
