//! `ScoutElastic\Highlight`: read the `highlight` of a hit by field name.

use serde_json::{Map, Value};

/// The highlight of one hit. `title` returns the snippets, `titleAsString` joins them with a space.
#[derive(Debug, Clone, PartialEq)]
pub struct Highlight {
    highlight: Map<String, Value>,
}

impl Highlight {
    /// Wrap the `highlight` object of a hit.
    #[must_use]
    pub const fn new(highlight: Map<String, Value>) -> Self {
        Self { highlight }
    }

    /// The highlight of a hit in a raw response, if it has one.
    #[must_use]
    pub fn of_hit(hit: &Value) -> Option<Self> {
        hit.get("highlight")?.as_object().cloned().map(Self::new)
    }

    /// The snippets of a field, or the joined text when the key ends in `AsString`; `None` for an unknown field.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<Value> {
        let field = key.replace("AsString", "");
        let value = self.highlight.get(&field)?;
        if field == key {
            return Some(value.clone());
        }
        let joined = value
            .as_array()
            .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
            .unwrap_or_default();
        Some(Value::String(joined))
    }
}
