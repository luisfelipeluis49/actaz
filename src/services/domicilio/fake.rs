//! In-memory Domicílio for tests and local development. Records every call, so tests can prove that the job never
//! opens anything (#81 J2) and that an opening sends the representative's CPF.

use std::sync::Mutex;

use serde_json::Value;

use super::{ApiAuth, ApiError, DomicilioApi, ListQuery, ListedCommunication, OpenResult, parse_item};
use crate::models::domicilio::CommunicationContent;
use crate::services::agents::BoxFuture;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FakeCall {
    List {
        from: String,
        to: String,
        on_behalf_of: String,
    },
    Open {
        process: String,
        communication: String,
        on_behalf_of: String,
    },
    Whoami {
        on_behalf_of: String,
    },
}

#[derive(Default)]
pub struct FakeDomicilioApi {
    /// Listing items in the portal's JSON shape, filtered by `dataComunicacao` like the real API.
    items: Mutex<Vec<Value>>,
    calls: Mutex<Vec<FakeCall>>,
    failing: Mutex<Option<u16>>,
    already_opened: Mutex<bool>,
}

impl FakeDomicilioApi {
    pub fn new(items: Vec<Value>) -> Self {
        Self {
            items: Mutex::new(items),
            ..Self::default()
        }
    }

    pub fn set_items(&self, items: Vec<Value>) {
        *lock(&self.items) = items;
    }

    /// Every following call fails with this HTTP status (`0` for a connection failure).
    pub fn fail_with(&self, status: u16) {
        *lock(&self.failing) = Some(status);
    }

    /// The next openings answer HTTP 422 ("já esta aceita").
    pub fn answer_already_opened(&self) {
        *lock(&self.already_opened) = true;
    }

    pub fn calls(&self) -> Vec<FakeCall> {
        lock(&self.calls).clone()
    }

    pub fn openings(&self) -> usize {
        self.calls()
            .iter()
            .filter(|c| matches!(c, FakeCall::Open { .. }))
            .count()
    }

    fn failure(&self, operation: &'static str) -> Option<ApiError> {
        lock(&self.failing).map(|status| ApiError {
            operation,
            http_status: (status != 0).then_some(status),
            reason: "fake failure",
        })
    }
}

impl DomicilioApi for FakeDomicilioApi {
    fn list<'a>(
        &'a self,
        auth: &'a ApiAuth,
        query: &'a ListQuery,
    ) -> BoxFuture<'a, Result<Vec<ListedCommunication>, ApiError>> {
        lock(&self.calls).push(FakeCall::List {
            from: query.from.to_string(),
            to: query.to.to_string(),
            on_behalf_of: auth.on_behalf_of.clone(),
        });
        let result = match self.failure("list") {
            Some(error) => Err(error),
            None => Ok(lock(&self.items)
                .iter()
                .filter_map(parse_item)
                .filter(|item| item.sent.literal >= query.from && item.sent.literal <= query.to)
                .collect()),
        };
        Box::pin(async move { result })
    }

    fn open<'a>(
        &'a self,
        auth: &'a ApiAuth,
        process: &'a str,
        communication: &'a str,
    ) -> BoxFuture<'a, Result<OpenResult, ApiError>> {
        lock(&self.calls).push(FakeCall::Open {
            process: process.to_string(),
            communication: communication.to_string(),
            on_behalf_of: auth.on_behalf_of.clone(),
        });
        let result = match self.failure("open") {
            Some(error) => Err(error),
            None if *lock(&self.already_opened) => Ok(OpenResult::AlreadyOpened),
            None => Ok(OpenResult::Opened(CommunicationContent {
                links: vec![format!("https://tribunal.invalid/teor/{communication}")],
                additional_links: Vec::new(),
            })),
        };
        Box::pin(async move { result })
    }

    fn whoami<'a>(&'a self, auth: &'a ApiAuth) -> BoxFuture<'a, Result<String, ApiError>> {
        lock(&self.calls).push(FakeCall::Whoami {
            on_behalf_of: auth.on_behalf_of.clone(),
        });
        let result = match self.failure("whoami") {
            Some(error) => Err(error),
            None => Ok("3fa85f64-5717-4562-b3fc-2c963f66afa6".to_string()),
        };
        Box::pin(async move { result })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}
