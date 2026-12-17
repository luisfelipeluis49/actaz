//! Parsing helpers shared by several test modules.

use laravel::time::{Timestamp, civil};
use serde_json::Value;

pub fn date(text: &str) -> civil::Date {
    text.parse().expect("valid date")
}

pub fn instant(text: &str) -> Timestamp {
    text.parse().expect("valid timestamp")
}

/// The ids of the agenda items of one `kind`.
pub fn ids_of(items: &[Value], kind: &str) -> Vec<i64> {
    items
        .iter()
        .filter(|item| item["kind"] == kind)
        .map(|item| item["id"].as_i64().expect("id"))
        .collect()
}
