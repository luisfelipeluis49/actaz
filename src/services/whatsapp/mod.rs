use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct OutboundWhatsappMessage {
    pub to_phone: String,
    pub body: String,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// WhatsApp Cloud API abstraction (config keys only in M0).
pub trait WhatsappClient: Send + Sync {
    fn send_text<'a>(&'a self, to_phone: &'a str, body: &'a str) -> BoxFuture<'a, laravel::Result<String>>;

    fn verify_webhook_token(&self, token: &str) -> bool;
}

/// In-memory fake WhatsApp client for tests and local development.
#[derive(Clone, Default)]
pub struct FakeWhatsappClient {
    pub sent: Arc<Mutex<Vec<OutboundWhatsappMessage>>>,
    pub verify_token: String,
}

impl FakeWhatsappClient {
    pub fn new(verify_token: impl Into<String>) -> Self {
        Self {
            sent: Arc::new(Mutex::new(Vec::new())),
            verify_token: verify_token.into(),
        }
    }
}

impl WhatsappClient for FakeWhatsappClient {
    fn send_text<'a>(&'a self, to_phone: &'a str, body: &'a str) -> BoxFuture<'a, laravel::Result<String>> {
        let msg = OutboundWhatsappMessage {
            to_phone: to_phone.to_string(),
            body: body.to_string(),
        };
        let sent = Arc::clone(&self.sent);
        Box::pin(async move {
            let mut guard = sent.lock().expect("whatsapp fake mutex poisoned");
            guard.push(msg);
            Ok(format!("wamid.fake.{}", guard.len()))
        })
    }

    fn verify_webhook_token(&self, token: &str) -> bool {
        !self.verify_token.is_empty() && self.verify_token == token
    }
}
