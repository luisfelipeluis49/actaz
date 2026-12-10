//! Deterministic sources for tests and local demos. `FakeProcessDataSource` never touches the network;
//! `NoNetworkProcessDataSource` is the fail-closed default when the test environment has no override.

use std::sync::Mutex;

use super::{BoxFuture, MovementQuery, ProcessDataSource, RawMovement, SourceError};

pub const SOURCE_KEY: &str = "fake";

#[derive(Default)]
pub struct FakeProcessDataSource {
    movements: Mutex<Vec<(String, RawMovement)>>,
    queries: Mutex<Vec<MovementQuery>>,
    failure: Mutex<Option<SourceError>>,
}

impl FakeProcessDataSource {
    pub fn new() -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self::default())
    }

    /// Adds a movement the provider reports for this CNJ number (20 digits).
    pub fn add(&self, cnj_digits: &str, movement: RawMovement) {
        self.movements
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((cnj_digits.to_string(), movement));
    }

    /// Makes every following fetch fail with this error (`None` restores normal answers).
    pub fn fail_with(&self, error: Option<SourceError>) {
        *self.failure.lock().unwrap_or_else(|e| e.into_inner()) = error;
    }

    /// Every query the provider received: tests assert that it carried only a CNJ number and a court code.
    pub fn queries(&self) -> Vec<MovementQuery> {
        self.queries.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl ProcessDataSource for FakeProcessDataSource {
    fn key(&self) -> &'static str {
        SOURCE_KEY
    }

    fn fetch<'a>(&'a self, query: &'a MovementQuery) -> BoxFuture<'a, Result<Vec<RawMovement>, SourceError>> {
        self.queries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(query.clone());
        let result = match self.failure.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            Some(error) => Err(error),
            None => Ok(self
                .movements
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .filter(|(digits, _)| *digits == query.cnj_digits)
                .map(|(_, movement)| movement.clone())
                .collect()),
        };
        Box::pin(async move { result })
    }
}

/// Fail-closed source for the test environment when nothing is injected.
#[derive(Default)]
pub struct NoNetworkProcessDataSource;

impl ProcessDataSource for NoNetworkProcessDataSource {
    fn key(&self) -> &'static str {
        "disabled"
    }

    fn fetch<'a>(&'a self, _query: &'a MovementQuery) -> BoxFuture<'a, Result<Vec<RawMovement>, SourceError>> {
        Box::pin(async {
            Err(SourceError {
                http_status: None,
                reason: super::REASON_UNAVAILABLE,
            })
        })
    }
}
