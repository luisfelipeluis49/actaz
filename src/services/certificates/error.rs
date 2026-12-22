//! Typed non-secret errors for ICP-Brasil A1 certificate loading, mTLS, and signing (#439, #436).

use laravel::time::Timestamp;

/// Reasons an X.509 certificate fails ICP-Brasil A1 shape validation.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum IcpBrasilViolation {
    #[error("certificate is not X.509 v3")]
    NotX509V3,
    #[error("CA certificate cannot be used as an end-entity signing certificate")]
    CertificateAuthorityNotAllowed,
    #[error("certificate KeyUsage does not authorize digitalSignature")]
    MissingDigitalSignatureKeyUsage,
    #[error("certificate lacks ICP-Brasil SubjectAltName OtherName for CPF (2.16.76.1.3.1) or CNPJ (2.16.76.1.3.3)")]
    MissingTaxIdExtension,
}

/// Safe errors returned by certificate operations; never contain passwords, PFX bytes, or key material.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CertificateError {
    #[error("wrong certificate password")]
    WrongPassword,
    #[error("PKCS#12 (.pfx/.p12) archive exceeds maximum size of {max_bytes} bytes")]
    PfxTooLarge { max_bytes: usize },
    #[error("malformed or unsupported PKCS#12 (.pfx/.p12) archive")]
    MalformedPfx,
    #[error("PKCS#12 archive does not contain a private key and matching leaf certificate")]
    MissingKeyPair,
    #[error("private key does not match the leaf certificate public key")]
    KeyCertMismatch,
    #[error("unsupported private key algorithm; ICP-Brasil A1 requires an RSA key")]
    UnsupportedKeyType,
    #[error("invalid X.509 certificate encoding")]
    InvalidCertificate,
    #[error("certificate is not yet valid (valid from {not_before})")]
    NotYetValid { not_before: Timestamp },
    #[error("certificate expired at {not_after}")]
    Expired { not_after: Timestamp },
    #[error("certificate does not match ICP-Brasil A1 shape: {0}")]
    NotIcpBrasil(#[from] IcpBrasilViolation),
    #[error("failed to build mutual-TLS identity for HTTP client")]
    TlsIdentityFailed,
    #[error("invalid XML input: {0}")]
    XmlParseFailed(String),
    #[error("invalid XML target Id '{0}'")]
    InvalidXmlId(String),
    #[error("duplicate XML elements share Id '{0}'")]
    DuplicateXmlId(String),
    #[error("XML element with Id '{0}' not found")]
    XmlElementNotFound(String),
    #[error("target XML element already has an enveloped XMLDSig Signature")]
    AlreadySigned,
    #[error("cryptographic signing failed")]
    SigningFailed,
}
