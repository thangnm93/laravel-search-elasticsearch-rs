//! The index mapping and settings the engine derives from the model's `#[search(..)]` marks.

use std::collections::BTreeMap;

use laravel::search::{Field, Index, Kind, Text};
use serde_json::{Map, Value, json};

use crate::config::{FieldOptions, IndexOptions};

/// The name of the soft-delete metadata field (`Searchable::pushSoftDeleteMetadata`).
pub const SOFT_DELETE_FIELD: &str = "__soft_deleted";

/// The Elasticsearch name of a marked field.
#[must_use]
pub fn field_name(options: &IndexOptions, column: &str) -> String {
    options.fields.get(column).and_then(|field| field.name.clone()).unwrap_or_else(|| column.to_owned())
}

/// The field that filters and sorts use: `<name>.keyword` for text, the field itself otherwise.
#[must_use]
pub fn exact_field(options: &IndexOptions, column: &str, kind: Kind) -> String {
    let name = field_name(options, column);
    match options.fields.get(column).and_then(|field| field.exact.as_deref()) {
        Some("") => name,
        Some(exact) => exact.to_owned(),
        None if kind == Kind::Text => format!("{name}.keyword"),
        None => name,
    }
}

fn kind_mapping(kind: Kind) -> Value {
    match kind {
        Kind::Text => json!({ "type": "text" }),
        Kind::Integer => json!({ "type": "long" }),
        Kind::Float => json!({ "type": "double" }),
        Kind::Bool => json!({ "type": "boolean" }),
        // Laravel stores times as Unix seconds.
        Kind::Timestamp | Kind::Date => json!({ "type": "date", "format": "epoch_second" }),
        Kind::Id => json!({ "type": "keyword" }),
    }
}

fn field_mapping(field: &Field, custom: Option<&FieldOptions>) -> Value {
    if let Some(mapping) = custom.and_then(|options| options.mapping.clone()) {
        return mapping;
    }
    let mut mapping = kind_mapping(field.kind);
    if field.kind == Kind::Text {
        if field.filter || field.sort {
            mapping["fields"] = json!({ "keyword": { "type": "keyword", "ignore_above": 256 } });
        }
        // `prefix` and `full_text` marks match as text like a bare `#[search]`.
        let _: Option<Text> = field.text;
    }
    mapping
}

/// The mapping of an index: the key, the marked fields and `__soft_deleted`, with the options' mapping merged over it.
#[must_use]
pub fn derive_mapping(index: &Index, options: &IndexOptions, soft_delete: bool) -> Value {
    let mut properties = Map::new();
    let key_kind = match index.key_kind {
        Kind::Text | Kind::Id => Kind::Id,
        other => other,
    };
    let key_custom = options.fields.get(index.key);
    properties.insert(
        field_name(options, index.key),
        key_custom.and_then(|field| field.mapping.clone()).unwrap_or_else(|| kind_mapping(key_kind)),
    );
    for field in index.fields {
        if field.name == index.key {
            continue;
        }
        properties.insert(field_name(options, field.name), field_mapping(field, options.fields.get(field.name)));
    }
    if soft_delete || options.trashed_field.is_some() {
        properties.insert(SOFT_DELETE_FIELD.to_owned(), json!({ "type": "integer" }));
    }
    let mut mapping = json!({ "dynamic": false, "properties": properties });
    if let Some(custom) = &options.mapping {
        deep_merge(&mut mapping, custom);
    }

    mapping
}

/// `array_merge_recursive` where the right side wins for scalars: objects merge, anything else is replaced.
pub fn deep_merge(target: &mut Value, source: &Value) {
    match (target, source) {
        (Value::Object(left), Value::Object(right)) => {
            for (key, value) in right {
                match left.get_mut(key) {
                    Some(existing) => deep_merge(existing, value),
                    None => {
                        left.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (target, source) => *target = source.clone(),
    }
}

/// Settings as Elasticsearch's flat form: dotted keys with string values (arrays of strings stay arrays), every key
/// under `index.`.
#[must_use]
pub fn flatten_settings(settings: &Value) -> BTreeMap<String, Value> {
    fn walk(prefix: &str, value: &Value, out: &mut BTreeMap<String, Value>) {
        match value {
            Value::Object(fields) => {
                for (key, item) in fields {
                    let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
                    walk(&path, item, out);
                }
            }
            Value::Array(items) => {
                out.insert(prefix.to_owned(), Value::Array(items.iter().map(text).collect()));
            }
            other => {
                out.insert(prefix.to_owned(), text(other));
            }
        }
    }
    fn text(value: &Value) -> Value {
        match value {
            Value::String(text) => Value::String(text.clone()),
            other => Value::String(other.to_string()),
        }
    }
    let mut out = BTreeMap::new();
    walk("", settings, &mut out);
    out.into_iter()
        .map(|(key, value)| {
            let key = if key.starts_with("index.") { key } else { format!("index.{key}") };
            (key, value)
        })
        .collect()
}

/// Settings Elasticsearch never lets an existing index change.
pub const FIXED_SETTINGS: [&str; 7] = [
    "index.number_of_shards",
    "index.number_of_routing_shards",
    "index.routing_partition_size",
    "index.sort.field",
    "index.sort.order",
    "index.sort.mode",
    "index.sort.missing",
];

/// The part of `wanted` that `current` (flat settings of the live index) does not have, without fixed settings.
#[must_use]
pub fn settings_to_change(
    wanted: &BTreeMap<String, Value>,
    current: &BTreeMap<String, Value>,
) -> BTreeMap<String, Value> {
    wanted
        .iter()
        .filter(|(key, value)| !FIXED_SETTINGS.contains(&key.as_str()) && current.get(*key) != Some(*value))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}
