//! In-memory source for tests and local development: DJEN-shaped items, filtered like the real API would.

use std::sync::Mutex;

use serde_json::Value;

use super::djen::parse_item;
use super::{Fetched, PublicationSource, RawPublication, SourceError, SourceQuery, html_to_text};
use crate::services::agents::BoxFuture;

pub const SOURCE_KEY: &str = "fake";

#[derive(Default)]
pub struct FakePublicationSource {
    items: Mutex<Vec<Value>>,
    queries: Mutex<Vec<SourceQuery>>,
    failing: Mutex<bool>,
}

impl FakePublicationSource {
    pub fn new(items: Vec<Value>) -> Self {
        Self {
            items: Mutex::new(items),
            ..Self::default()
        }
    }

    /// Replaces the items the source holds (e.g. to simulate an edit or a cancellation).
    pub fn set_items(&self, items: Vec<Value>) {
        *self.items.lock().unwrap_or_else(|e| e.into_inner()) = items;
    }

    /// Makes every following query fail with HTTP 503.
    pub fn fail(&self) {
        *self.failing.lock().unwrap_or_else(|e| e.into_inner()) = true;
    }

    pub fn queries(&self) -> Vec<SourceQuery> {
        self.queries.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn answer(&self, query: &SourceQuery) -> Result<Fetched, SourceError> {
        self.queries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(query.clone());
        if *self.failing.lock().unwrap_or_else(|e| e.into_inner()) {
            return Err(SourceError {
                query_kind: query.kind(),
                http_status: Some(503),
                reason: "unexpected status",
            });
        }

        let (from, to) = query.range();
        let items = self
            .items
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter_map(parse_item)
            .filter(|item| item.availability_date >= from && item.availability_date <= to)
            .filter(|item| matches_query(item, query))
            .collect();

        Ok(Fetched {
            items,
            http_status: Some(200),
            requests: 1,
        })
    }
}

fn matches_query(item: &RawPublication, query: &SourceQuery) -> bool {
    match query {
        SourceQuery::ByOab { number, state, .. } => item
            .lawyers
            .iter()
            .any(|l| l.number.as_ref() == Some(number) && l.state.as_ref() == Some(state)),
        SourceQuery::ByCaseNumber { digits, .. } => item.case_digits().as_ref() == Some(digits),
        SourceQuery::ByPartyName { name, .. } => {
            let needle = name.trim().to_lowercase();
            !needle.is_empty() && item.party_names.iter().any(|p| p.to_lowercase().contains(&needle))
        }
        SourceQuery::ByCustomTerm { term, .. } => {
            let needle = term.trim().to_lowercase();
            !needle.is_empty()
                && (item.text.to_lowercase().contains(&needle)
                    || html_to_text(&item.text).to_lowercase().contains(&needle))
        }
    }
}

impl PublicationSource for FakePublicationSource {
    fn key(&self) -> &'static str {
        SOURCE_KEY
    }

    fn fetch<'a>(&'a self, query: &'a SourceQuery) -> BoxFuture<'a, Result<Fetched, SourceError>> {
        let result = self.answer(query);
        Box::pin(async move { result })
    }
}
