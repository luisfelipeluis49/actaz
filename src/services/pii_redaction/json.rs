//! Redact and restore the strings inside JSON values (tool arguments and tool results).

use serde_json::{Map, Value};

use super::map::{PlaceholderMap, redact, restore};

/// Every string value and object key goes through [`redact`]; numbers, booleans and null are kept.
pub(super) fn redact_value(value: &Value, map: &mut PlaceholderMap) -> Value {
    match value {
        Value::String(text) => Value::String(redact(text, map)),
        Value::Array(items) => Value::Array(items.iter().map(|item| redact_value(item, map)).collect()),
        Value::Object(fields) => Value::Object(redact_fields(fields, map)),
        other => other.clone(),
    }
}

fn redact_fields(fields: &Map<String, Value>, map: &mut PlaceholderMap) -> Map<String, Value> {
    let mut out = Map::new();
    for (key, item) in fields {
        let key = redact(key, map);
        out.insert(key, redact_value(item, map));
    }
    out
}

/// Placeholders in string values and keys become the original text before a tool sees the arguments.
pub(super) fn restore_value(value: &Value, map: &PlaceholderMap) -> Value {
    match value {
        Value::String(text) => Value::String(restore(text, map)),
        Value::Array(items) => Value::Array(items.iter().map(|item| restore_value(item, map)).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, item)| (restore(key, map), restore_value(item, map)))
                .collect(),
        ),
        other => other.clone(),
    }
}
