//! The request payloads of the PHP driver (`ScoutElastic\Payloads\*`), ported one to one.
//!
//! A payload is the array that the PHP Elasticsearch client receives: `index`, `type`, `id`, `body`, `refresh`,
//! `client.ignore`, and any other key as a query parameter. The engine builds the same payloads and sends them with
//! [`ElasticClient`](crate::ElasticClient), so a payload test proves what reaches Elasticsearch.

use serde_json::{Map, Value};

use crate::error::{Error, Result};

/// PHP `empty()` for a JSON value: `null`, `false`, `0`, `0.0`, `""`, `"0"`, `[]` and `{}`.
#[must_use]
pub fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Bool(flag) => !flag,
        Value::Number(number) => number.as_f64() == Some(0.0),
        Value::String(text) => text.is_empty() || text == "0",
        Value::Array(items) => items.is_empty(),
        Value::Object(fields) => fields.is_empty(),
    }
}

/// An index as the payloads see it: `IndexConfigurator::getName()` and, for a `Migratable` configurator, the write
/// alias `getWriteAlias()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexTarget {
    /// The index (or alias) that searches read.
    pub name: String,
    /// The alias that writes use, `<name>_write` for a migratable index.
    pub write_alias: Option<String>,
}

impl IndexTarget {
    /// An index without a write alias.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), write_alias: None }
    }

    /// The same index with the `<name>_write` alias of `Migratable::getWriteAlias()`.
    #[must_use]
    pub fn migratable(mut self) -> Self {
        self.write_alias = Some(format!("{}_write", self.name));
        self
    }
}

/// `Arr::set`: set a value under a dot path, creating or replacing the arrays on the way.
fn set_path(root: &mut Map<String, Value>, path: &str, value: Value) {
    let mut keys = path.split('.').peekable();
    let mut current = root;
    while let Some(key) = keys.next() {
        if keys.peek().is_none() {
            current.insert(key.to_owned(), value);
            return;
        }
        let entry = current.entry(key.to_owned()).or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        let Value::Object(next) = entry else { return };
        current = next;
    }
}

/// `Arr::get`: read a value under a dot path.
fn get_path<'a>(root: &'a Map<String, Value>, path: &str) -> Option<&'a Value> {
    let mut keys = path.split('.');
    let mut current = root.get(keys.next()?)?;
    for key in keys {
        current = match current {
            Value::Object(fields) => fields.get(key)?,
            Value::Array(items) => items.get(key.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

/// `ScoutElastic\Payloads\RawPayload`, with the protected keys of `HasProtectedKeys`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RawPayload {
    payload: Map<String, Value>,
    protected: Vec<&'static str>,
}

impl RawPayload {
    /// An empty payload.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn guarded(protected: &[&'static str]) -> Self {
        Self { payload: Map::new(), protected: protected.to_vec() }
    }

    /// Set a value under a dot path. A protected key is left alone.
    #[must_use]
    pub fn set(mut self, key: &str, value: impl Into<Value>) -> Self {
        if !self.protected.contains(&key) {
            set_path(&mut self.payload, key, value.into());
        }
        self
    }

    /// Set the value unless it is empty (PHP `empty()`).
    #[must_use]
    pub fn set_if_not_empty(self, key: &str, value: impl Into<Value>) -> Self {
        let value = value.into();
        if is_empty(&value) { self } else { self.set(key, value) }
    }

    /// Set the value unless it is `null`.
    #[must_use]
    pub fn set_if_not_null(self, key: &str, value: impl Into<Value>) -> Self {
        let value = value.into();
        if value.is_null() { self } else { self.set(key, value) }
    }

    /// Whether the dot path exists.
    #[must_use]
    pub fn has(&self, key: &str) -> bool {
        get_path(&self.payload, key).is_some()
    }

    /// Append a value to the list under the key, wrapping a scalar that is there.
    #[must_use]
    pub fn add(mut self, key: &str, value: impl Into<Value>) -> Self {
        let mut items = match get_path(&self.payload, key) {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => items.clone(),
            Some(other) => vec![other.clone()],
        };
        items.push(value.into());
        set_path(&mut self.payload, key, Value::Array(items));
        self
    }

    /// Append the value unless it is empty.
    #[must_use]
    pub fn add_if_not_empty(self, key: &str, value: impl Into<Value>) -> Self {
        let value = value.into();
        if is_empty(&value) { self } else { self.add(key, value) }
    }

    /// The value under the dot path, or `default` when it is missing.
    #[must_use]
    pub fn get_or(&self, key: &str, default: impl Into<Value>) -> Value {
        get_path(&self.payload, key).cloned().unwrap_or_else(|| default.into())
    }

    /// The whole payload.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::Object(self.payload.clone())
    }

    fn replace(&mut self, key: &str, value: Value) {
        set_path(&mut self.payload, key, value);
    }
}

macro_rules! payload_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq)]
        pub struct $name(RawPayload);

        impl $name {
            /// Set a value under a dot path; the protected keys are left alone.
            #[must_use]
            pub fn set(self, key: &str, value: impl Into<Value>) -> Self { Self(self.0.set(key, value)) }
            /// Set the value unless it is empty.
            #[must_use]
            pub fn set_if_not_empty(self, key: &str, value: impl Into<Value>) -> Self { Self(self.0.set_if_not_empty(key, value)) }
            /// Set the value unless it is `null`.
            #[must_use]
            pub fn set_if_not_null(self, key: &str, value: impl Into<Value>) -> Self { Self(self.0.set_if_not_null(key, value)) }
            /// Whether the dot path exists.
            #[must_use]
            pub fn has(&self, key: &str) -> bool { self.0.has(key) }
            /// Append a value to the list under the key.
            #[must_use]
            pub fn add(self, key: &str, value: impl Into<Value>) -> Self { Self(self.0.add(key, value)) }
            /// Append the value unless it is empty.
            #[must_use]
            pub fn add_if_not_empty(self, key: &str, value: impl Into<Value>) -> Self { Self(self.0.add_if_not_empty(key, value)) }
            /// The value under the dot path, or `default`.
            #[must_use]
            pub fn get_or(&self, key: &str, default: impl Into<Value>) -> Value { self.0.get_or(key, default) }
            /// The whole payload.
            #[must_use]
            pub fn to_value(&self) -> Value { self.0.to_value() }

            /// Send the payload to the target's write alias (`IndexPayload::useAlias('write')`).
            ///
            /// # Errors
            ///
            /// Fails when the index has no write alias, as the PHP configurator without `Migratable` does.
            pub fn use_alias(mut self, target: &IndexTarget, alias: &str) -> Result<Self> {
                match (alias, &target.write_alias) {
                    ("write", Some(name)) => {
                        self.0.replace("index", Value::String(name.clone()));
                        Ok(self)
                    }
                    _ => Err(Error::Payload(format!(
                        "the index `{}` doesn't have getter for the {alias} alias",
                        target.name
                    ))),
                }
            }
        }
    };
}

payload_type!(
    /// `ScoutElastic\Payloads\IndexPayload`: `index` is protected.
    IndexPayload
);
payload_type!(
    /// `ScoutElastic\Payloads\TypePayload`: `index` and `type` are protected.
    TypePayload
);
payload_type!(
    /// `ScoutElastic\Payloads\DocumentPayload`: `index`, `type` and `id` are protected.
    DocumentPayload
);

impl IndexPayload {
    /// A payload for the target's index.
    #[must_use]
    pub fn new(target: &IndexTarget) -> Self {
        let mut raw = RawPayload::guarded(&["index"]);
        raw.replace("index", Value::String(target.name.clone()));
        Self(raw)
    }
}

impl TypePayload {
    /// A payload for the target's index and the model's type (`searchableAs()`).
    #[must_use]
    pub fn new(target: &IndexTarget, type_name: &str) -> Self {
        let mut raw = RawPayload::guarded(&["index", "type"]);
        raw.replace("index", Value::String(target.name.clone()));
        raw.replace("type", Value::String(type_name.to_owned()));
        Self(raw)
    }
}

impl DocumentPayload {
    /// A payload for one document.
    ///
    /// # Errors
    ///
    /// Fails when the key is `null`: "The key value must be set to construct a payload".
    pub fn new(target: &IndexTarget, type_name: &str, id: Value) -> Result<Self> {
        if id.is_null() {
            return Err(Error::Payload("the key value must be set to construct a payload for the document".to_owned()));
        }
        let mut raw = RawPayload::guarded(&["index", "type", "id"]);
        raw.replace("index", Value::String(target.name.clone()));
        raw.replace("type", Value::String(type_name.to_owned()));
        raw.replace("id", id);
        Ok(Self(raw))
    }
}
