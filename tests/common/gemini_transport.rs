use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use app::services::agents::gemini::{
    GeminiTransport, GeminiTransportFuture, ProviderHttpRequest, ProviderHttpResponse,
};
use app::services::publications::rate_limiter::{Clock, FakeClock};
use laravel::Application;
use laravel::http::client::reqwest::header::HeaderMap;
use serde_json::Value;

#[derive(Default)]
pub struct FakeGeminiTransport {
    responses: Mutex<VecDeque<ProviderHttpResponse>>,
    requests: Mutex<Vec<ProviderHttpRequest>>,
}

impl FakeGeminiTransport {
    pub fn install(app: &Application, responses: impl IntoIterator<Item = ProviderHttpResponse>) -> Arc<Self> {
        let fake = Arc::new(Self {
            responses: Mutex::new(responses.into_iter().collect()),
            requests: Mutex::new(Vec::new()),
        });
        app.swap_as(Arc::clone(&fake) as Arc<dyn GeminiTransport>);
        fake
    }

    pub fn requests(&self) -> Vec<ProviderHttpRequest> {
        self.requests.lock().expect("Gemini request lock poisoned").clone()
    }
}

impl GeminiTransport for FakeGeminiTransport {
    fn send<'a>(&'a self, request: ProviderHttpRequest) -> GeminiTransportFuture<'a> {
        Box::pin(async move {
            self.requests
                .lock()
                .expect("Gemini request lock poisoned")
                .push(request);
            Ok(self
                .responses
                .lock()
                .expect("Gemini response lock poisoned")
                .pop_front()
                .expect("unexpected Gemini request: no fake response was registered"))
        })
    }

    /// The pauses between attempts take no time.
    fn clock(&self) -> Arc<dyn Clock> {
        Arc::new(FakeClock::default())
    }
}

pub fn response(status: u16, body: Value) -> ProviderHttpResponse {
    ProviderHttpResponse {
        status,
        headers: HeaderMap::new(),
        body: serde_json::to_vec(&body).expect("test response should serialize"),
    }
}

pub fn interaction_reply(id: &str, model: &str, text: &str) -> Value {
    serde_json::json!({
        "id": id,
        "model": model,
        "status": "completed",
        "steps": [{
            "type": "model_output",
            "content": [{ "type": "text", "text": text }]
        }],
        "usage": {
            "total_input_tokens": 42,
            "total_output_tokens": 12,
            "total_tokens": 54
        }
    })
}
