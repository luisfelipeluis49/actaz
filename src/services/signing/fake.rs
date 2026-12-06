//! Deterministic signers for tests and local demos. `FakeSigner` never touches the network; `NoNetworkSigner` is the
//! fail-closed default when the test environment has no override.

use std::sync::{Arc, Mutex};

use super::{BoxFuture, OutboundDocument, ProviderState, Signer};

#[derive(Default)]
pub struct FakeSigner {
    state: Mutex<Option<ProviderState>>,
    sent: Mutex<Vec<SentRecord>>,
    fail_next_send: Mutex<bool>,
}

/// What the fake provider received. The PDF bytes are kept so tests can compare the digest that left ActaZ.
#[derive(Clone, Debug)]
pub struct SentRecord {
    pub external_ref: String,
    pub pdf: Vec<u8>,
    pub signer_count: usize,
    pub callback_url: String,
}

impl FakeSigner {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// The state the provider reports on the next `fetch` (the default is pending).
    pub fn set_state(&self, state: ProviderState) {
        *self.state.lock().expect("fake signer state") = Some(state);
    }

    pub fn fail_next_send(&self) {
        *self.fail_next_send.lock().expect("fake signer flag") = true;
    }

    pub fn sent(&self) -> Vec<SentRecord> {
        self.sent.lock().expect("fake signer sent").clone()
    }
}

impl Signer for FakeSigner {
    fn provider(&self) -> &'static str {
        "fake"
    }

    fn send<'a>(&'a self, document: OutboundDocument<'a>) -> BoxFuture<'a, laravel::Result<String>> {
        Box::pin(async move {
            {
                let mut fail = self.fail_next_send.lock().expect("fake signer flag");
                if *fail {
                    *fail = false;
                    return Err(laravel::abort_with(502, "O provedor de assinatura não respondeu."));
                }
            }
            let provider_ref = format!("fake-{}", uuid::Uuid::new_v4().simple());
            self.sent.lock().expect("fake signer sent").push(SentRecord {
                external_ref: document.external_ref.to_string(),
                pdf: document.pdf.to_vec(),
                signer_count: document.signers.len(),
                callback_url: document.callback_url.to_string(),
            });
            Ok(provider_ref)
        })
    }

    fn fetch<'a>(&'a self, _provider_ref: &'a str) -> BoxFuture<'a, laravel::Result<ProviderState>> {
        Box::pin(async move {
            Ok(self
                .state
                .lock()
                .expect("fake signer state")
                .clone()
                .unwrap_or(ProviderState::Pending))
        })
    }
}

/// Fail-closed signer for the test environment when nothing is injected.
#[derive(Default)]
pub struct NoNetworkSigner;

impl Signer for NoNetworkSigner {
    fn provider(&self) -> &'static str {
        "disabled"
    }

    fn send<'a>(&'a self, _document: OutboundDocument<'a>) -> BoxFuture<'a, laravel::Result<String>> {
        Box::pin(async { Err(laravel::abort_with(503, "Assinatura não configurada.")) })
    }

    fn fetch<'a>(&'a self, _provider_ref: &'a str) -> BoxFuture<'a, laravel::Result<ProviderState>> {
        Box::pin(async { Err(laravel::abort_with(503, "Assinatura não configurada.")) })
    }
}
