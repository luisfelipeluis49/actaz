use app::services::agents::gemini::{
    GeminiProvider, GeminiTransport, GeminiTransportFuture, ProviderHttpRequest, ProviderHttpResponse, TransportError,
};
use laravel::http::client::reqwest::header::HeaderMap;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

mod calls;
mod options;

#[derive(Default)]
struct FakeTransport {
    responses: Mutex<VecDeque<ProviderHttpResponse>>,
    requests: Mutex<Vec<ProviderHttpRequest>>,
}

impl FakeTransport {
    fn new(responses: impl IntoIterator<Item = ProviderHttpResponse>) -> Self {
        Self {
            responses: Mutex::new(responses.into_iter().collect()),
            requests: Mutex::new(Vec::new()),
        }
    }

    fn requests(&self) -> Vec<ProviderHttpRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl GeminiTransport for FakeTransport {
    fn send<'a>(&'a self, request: ProviderHttpRequest) -> GeminiTransportFuture<'a> {
        Box::pin(async move {
            self.requests.lock().unwrap().push(request);
            self.responses
                .lock()
                .unwrap()
                .pop_front()
                .ok_or(TransportError::Network)
        })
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
