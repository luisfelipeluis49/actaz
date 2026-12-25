pub mod assistant;
pub mod connection;
pub mod meta;
pub mod opt_in;
pub mod registration;
pub mod retention;
pub mod sender;
pub mod templates;
pub mod webhook;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

pub use meta::{
    MetaWhatsappClient, NoNetworkWhatsappTransport, ReqwestWhatsappTransport, WhatsappError, WhatsappTransport,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutboundWhatsappMessage {
    pub to_phone: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutboundWhatsappTemplate {
    pub to_phone: String,
    pub template_name: String,
    pub language_code: String,
    pub body_params: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadedWhatsappMedia {
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Container-bound optional client override for deterministic tests with `FakeWhatsappClient`.
#[derive(Clone, Default)]
pub struct WhatsappClientOverride(pub Option<Arc<dyn WhatsappClient>>);

/// Container-bound optional transport override for deterministic tests.
#[derive(Clone, Default)]
pub struct WhatsappTransportOverride(pub Option<Arc<dyn WhatsappTransport>>);

/// WhatsApp Cloud API abstraction (ADR 0057, ADR 0060).
pub trait WhatsappClient: Send + Sync {
    fn send_text<'a>(&'a self, to_phone: &'a str, body: &'a str) -> BoxFuture<'a, laravel::Result<String>>;

    fn send_template<'a>(
        &'a self,
        to_phone: &'a str,
        template_name: &'a str,
        language_code: &'a str,
        body_params: &'a [String],
    ) -> BoxFuture<'a, laravel::Result<String>>;

    fn download_media<'a>(&'a self, media_id: &'a str) -> BoxFuture<'a, laravel::Result<DownloadedWhatsappMedia>>;

    fn verify_webhook_token(&self, token: &str) -> bool;
}

/// In-memory fake WhatsApp client for tests and local development.
#[derive(Clone, Default)]
pub struct FakeWhatsappClient {
    pub sent: Arc<Mutex<Vec<OutboundWhatsappMessage>>>,
    pub sent_templates: Arc<Mutex<Vec<OutboundWhatsappTemplate>>>,
    pub media_files: Arc<Mutex<HashMap<String, Result<DownloadedWhatsappMedia, String>>>>,
    pub verify_token: String,
}

impl FakeWhatsappClient {
    pub fn new(verify_token: impl Into<String>) -> Self {
        Self {
            sent: Arc::new(Mutex::new(Vec::new())),
            sent_templates: Arc::new(Mutex::new(Vec::new())),
            media_files: Arc::new(Mutex::new(HashMap::new())),
            verify_token: verify_token.into(),
        }
    }

    pub fn stub_media(&self, media_id: impl Into<String>, mime_type: impl Into<String>, bytes: Vec<u8>) {
        self.media_files
            .lock()
            .expect("whatsapp fake media mutex poisoned")
            .insert(
                media_id.into(),
                Ok(DownloadedWhatsappMedia {
                    mime_type: mime_type.into(),
                    bytes,
                }),
            );
    }

    pub fn stub_media_error(&self, media_id: impl Into<String>, message: impl Into<String>) {
        self.media_files
            .lock()
            .expect("whatsapp fake media mutex poisoned")
            .insert(media_id.into(), Err(message.into()));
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

    fn send_template<'a>(
        &'a self,
        to_phone: &'a str,
        template_name: &'a str,
        language_code: &'a str,
        body_params: &'a [String],
    ) -> BoxFuture<'a, laravel::Result<String>> {
        let msg = OutboundWhatsappTemplate {
            to_phone: to_phone.to_string(),
            template_name: template_name.to_string(),
            language_code: language_code.to_string(),
            body_params: body_params.to_vec(),
        };
        let sent_templates = Arc::clone(&self.sent_templates);
        Box::pin(async move {
            let mut guard = sent_templates.lock().expect("whatsapp fake templates mutex poisoned");
            guard.push(msg);
            Ok(format!("wamid.fake.tpl.{}", guard.len()))
        })
    }

    fn download_media<'a>(&'a self, media_id: &'a str) -> BoxFuture<'a, laravel::Result<DownloadedWhatsappMedia>> {
        let media_id = media_id.to_string();
        let media_files = Arc::clone(&self.media_files);
        Box::pin(async move {
            let stub = media_files
                .lock()
                .expect("whatsapp fake media mutex poisoned")
                .get(&media_id)
                .cloned();
            match stub {
                Some(Ok(media)) => Ok(media),
                Some(Err(msg)) => Err(laravel::abort_with(502, msg)),
                None => Ok(DownloadedWhatsappMedia {
                    mime_type: "application/octet-stream".to_string(),
                    bytes: format!("fake-media:{media_id}").into_bytes(),
                }),
            }
        })
    }

    fn verify_webhook_token(&self, token: &str) -> bool {
        use subtle::ConstantTimeEq;
        !self.verify_token.is_empty() && bool::from(self.verify_token.as_bytes().ct_eq(token.as_bytes()))
    }
}
