//! RSA-SHA1 signing for São Paulo only.
//!
//! The city's manual (v3.4.2, pp. 16-17 and 57) still demands SHA-1 for the message signature, the RPS
//! signature, and the cancellation signature. No other module may offer it.

use base64::Engine;
use pkcs8::DecodePrivateKey;
use rsa::PrivateKey as RsaPrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::signature::{SignatureEncoding, Signer};
use sha1::{Digest, Sha1};

use crate::services::certificates::{CertificateError, LoadedA1Certificate, XmlSigner};

pub(super) struct RsaSha1;

impl XmlSigner for RsaSha1 {
    fn signature_method_uri(&self) -> &'static str {
        "http://www.w3.org/2000/09/xmldsig#rsa-sha1"
    }

    fn digest_method_uri(&self) -> &'static str {
        "http://www.w3.org/2000/09/xmldsig#sha1"
    }

    fn digest(&self, bytes: &[u8]) -> Vec<u8> {
        Sha1::digest(bytes).to_vec()
    }

    fn sign(&self, cert: &LoadedA1Certificate, bytes: &[u8]) -> Result<Vec<u8>, CertificateError> {
        let key = RsaPrivateKey::from_pkcs8_der(cert.private_key_pkcs8_der())
            .map_err(|_| CertificateError::UnsupportedKeyType)?;
        Ok(SigningKey::<Sha1>::new(key).sign(bytes).to_bytes().into_vec())
    }
}

/// Signs one of the fixed-width ASCII texts of `signature_text` and encodes it in Base64.
pub(super) fn sign_text(cert: &LoadedA1Certificate, text: &str) -> Result<String, CertificateError> {
    let signature = RsaSha1.sign(cert, text.as_bytes())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(signature))
}
