//! Deterministic test double for `CourtFiler` (#212, reusable by #359). Zero network.

use std::sync::Mutex;

use crate::services::court_filing::{BoxFuture, CourtFiler, CourtFilerError, FilingRequest, FilingSubmissionResult};

enum FakeBehavior {
    Succeed {
        protocol_number: String,
        receipt_bytes: Vec<u8>,
        receipt_mime: String,
    },
    Fail {
        code: &'static str,
        retryable: bool,
    },
    HandoffRequired {
        code: &'static str,
    },
}

pub struct FakeCourtFiler {
    behavior: FakeBehavior,
    recorded: Mutex<Vec<FilingRequest>>,
}

impl FakeCourtFiler {
    pub fn succeed_with(
        protocol_number: impl Into<String>,
        receipt_bytes: Vec<u8>,
        receipt_mime: impl Into<String>,
    ) -> Self {
        Self {
            behavior: FakeBehavior::Succeed {
                protocol_number: protocol_number.into(),
                receipt_bytes,
                receipt_mime: receipt_mime.into(),
            },
            recorded: Mutex::new(Vec::new()),
        }
    }

    pub fn fail_with(code: &'static str, retryable: bool) -> Self {
        Self {
            behavior: FakeBehavior::Fail { code, retryable },
            recorded: Mutex::new(Vec::new()),
        }
    }

    pub fn handoff_required(code: &'static str) -> Self {
        Self {
            behavior: FakeBehavior::HandoffRequired { code },
            recorded: Mutex::new(Vec::new()),
        }
    }

    pub fn recorded_requests(&self) -> Vec<FilingRequest> {
        self.recorded.lock().expect("fake court filer lock").clone()
    }
}

impl CourtFiler for FakeCourtFiler {
    fn channel(&self) -> &'static str {
        "fake"
    }

    fn submit<'a>(
        &'a self,
        request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        Box::pin(async move {
            self.recorded
                .lock()
                .expect("fake court filer lock")
                .push(request.clone());
            match &self.behavior {
                FakeBehavior::Succeed {
                    protocol_number,
                    receipt_bytes,
                    receipt_mime,
                } => Ok(FilingSubmissionResult {
                    protocol_number: protocol_number.clone(),
                    filed_at: laravel::now().timestamp(),
                    receipt_bytes: receipt_bytes.clone(),
                    receipt_mime: receipt_mime.clone(),
                    external_reference: Some("fake-ref-001".to_string()),
                    evidence_screenshots: Vec::new(),
                }),
                FakeBehavior::Fail { code, retryable } => Err(CourtFilerError::failure(code, *retryable)),
                FakeBehavior::HandoffRequired { code } => Err(CourtFilerError::handoff(code)),
            }
        })
    }
}
