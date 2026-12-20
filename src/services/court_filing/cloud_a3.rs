//! Cloud A3 CSC API `signHash` signer abstraction and offline test double (#359, ADR 0056 & ADR 0079).

use std::sync::Mutex;

use base64::Engine;

use crate::services::court_filing::BoxFuture;

#[derive(Clone, Debug)]
pub struct SignedHash {
    pub signature_b64: String,
    pub algorithm: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudA3Error {
    pub code: &'static str,
    pub retryable: bool,
}

pub trait CloudA3Signer: Send + Sync {
    fn sign_hash<'a>(
        &'a self,
        provider: &'a str,
        credential_ref: &'a str,
        sha256_hex: &'a str,
    ) -> BoxFuture<'a, Result<SignedHash, CloudA3Error>>;
}

/// Default production stub until a live PSC (BirdID/VIDaaS/SafeID) OAuth/CSC endpoint is configured.
#[derive(Clone, Copy, Debug, Default)]
pub struct DisabledCloudA3Signer;

impl CloudA3Signer for DisabledCloudA3Signer {
    fn sign_hash<'a>(
        &'a self,
        _provider: &'a str,
        _credential_ref: &'a str,
        _sha256_hex: &'a str,
    ) -> BoxFuture<'a, Result<SignedHash, CloudA3Error>> {
        Box::pin(async {
            Err(CloudA3Error {
                code: "cloud_a3_unconfigured",
                retryable: false,
            })
        })
    }
}

#[derive(Clone, Debug)]
enum FakeSignerBehavior {
    Succeed,
    Denied,
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct RecordedSignCall {
    pub provider: String,
    pub sha256_hex: String,
}

/// Deterministic offline test double for `CloudA3Signer`. Never reaches the network.
pub struct FakeCloudA3Signer {
    behavior: FakeSignerBehavior,
    calls: Mutex<Vec<RecordedSignCall>>,
}

impl FakeCloudA3Signer {
    pub fn succeeding() -> Self {
        Self {
            behavior: FakeSignerBehavior::Succeed,
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn denied() -> Self {
        Self {
            behavior: FakeSignerBehavior::Denied,
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn unavailable() -> Self {
        Self {
            behavior: FakeSignerBehavior::Unavailable,
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn recorded_calls(&self) -> Vec<RecordedSignCall> {
        self.calls.lock().expect("fake cloud a3 signer lock").clone()
    }
}

impl CloudA3Signer for FakeCloudA3Signer {
    fn sign_hash<'a>(
        &'a self,
        provider: &'a str,
        _credential_ref: &'a str,
        sha256_hex: &'a str,
    ) -> BoxFuture<'a, Result<SignedHash, CloudA3Error>> {
        let provider = provider.to_string();
        let sha256_hex = sha256_hex.to_string();
        let behavior = self.behavior.clone();
        Box::pin(async move {
            self.calls
                .lock()
                .expect("fake cloud a3 signer lock")
                .push(RecordedSignCall {
                    provider: provider.clone(),
                    sha256_hex: sha256_hex.clone(),
                });
            fake_sign_outcome(&behavior, &provider, &sha256_hex)
        })
    }
}

fn fake_sign_outcome(
    behavior: &FakeSignerBehavior,
    provider: &str,
    sha256_hex: &str,
) -> Result<SignedHash, CloudA3Error> {
    match behavior {
        FakeSignerBehavior::Succeed => {
            let sig = base64::engine::general_purpose::STANDARD.encode(format!("fake-cms:{provider}:{sha256_hex}"));
            Ok(SignedHash {
                signature_b64: sig,
                algorithm: "SHA256withRSA".to_string(),
            })
        }
        FakeSignerBehavior::Denied => Err(CloudA3Error {
            code: "cloud_a3_denied",
            retryable: false,
        }),
        FakeSignerBehavior::Unavailable => Err(CloudA3Error {
            code: "cloud_a3_unavailable",
            retryable: true,
        }),
    }
}
