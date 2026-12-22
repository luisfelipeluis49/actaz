use app::services::agents::gemini::{
    GeminiProvider, GeminiTransport, GeminiTransportFuture, ProviderHttpRequest, ProviderHttpResponse, TransportError,
};
use app::services::publications::rate_limiter::{Clock, FakeClock};
use laravel::http::client::reqwest::header::HeaderMap;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

mod attempts;
mod calls;
mod options;

#[derive(Default)]
struct FakeTransport {
    hangs: AtomicUsize,
    responses: Mutex<VecDeque<ProviderHttpResponse>>,
    requests: Mutex<Vec<ProviderHttpRequest>>,
    /// Moves only while a request hangs and in the pauses between attempts.
    clock: Arc<FakeClock>,
}

impl FakeTransport {
    fn new(responses: impl IntoIterator<Item = ProviderHttpResponse>) -> Self {
        Self::hanging(0, responses)
    }

    /// The first `hangs` requests get no answer in their time, the next ones get `responses`.
    fn hanging(hangs: usize, responses: impl IntoIterator<Item = ProviderHttpResponse>) -> Self {
        Self {
            hangs: AtomicUsize::new(hangs),
            responses: Mutex::new(responses.into_iter().collect()),
            ..Default::default()
        }
    }

    fn requests(&self) -> Vec<ProviderHttpRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl GeminiTransport for FakeTransport {
    fn send<'a>(&'a self, request: ProviderHttpRequest) -> GeminiTransportFuture<'a> {
        Box::pin(async move {
            let time = request.timeout;
            self.requests.lock().unwrap().push(request);
            let hangs = self
                .hangs
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| left.checked_sub(1));
            if hangs.is_ok() {
                self.clock.advance(time);
                return Err(TransportError::Timeout);
            }
            self.responses
                .lock()
                .unwrap()
                .pop_front()
                .ok_or(TransportError::Network)
        })
    }

    fn clock(&self) -> Arc<dyn Clock> {
        self.clock.clone()
    }
}

fn fake_response(status: u16, body: Value) -> ProviderHttpResponse {
    ProviderHttpResponse {
        status,
        headers: HeaderMap::new(),
        body: serde_json::to_vec(&body).unwrap(),
    }
}

fn configured_provider(transport: Arc<dyn GeminiTransport>, fallbacks: Vec<String>) -> GeminiProvider {
    GeminiProvider::with_transport(
        "synthetic-key-for-test",
        [
            "fast-model-test".into(),
            "balanced-model-test".into(),
            "reasoning-model-test".into(),
        ],
        fallbacks,
        "embedding-model-test",
        transport,
    )
}
