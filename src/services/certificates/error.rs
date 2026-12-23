//! Typed non-secret errors for ICP-Brasil A1 certificate loading, mTLS, and signing (#439, #436).
//!
//! Errors carry only the error kind and optional structural position; they never quote passwords,
//! key bytes, XML text, or XML Ids (which embed the firm's CNPJ).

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

/// Safe errors returned by certificate operations; never contain passwords, PFX bytes, key material, or XML Ids.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CertificateError {
    #[error("wrong certificate password")]
    WrongPassword,
    #[error("PKCS#12 (.pfx/.p12) archive exceeds maximum size of {max_bytes} bytes")]
    PfxTooLarge { max_bytes: usize },
    #[error("PKCS#12 archive uses an unsupported encryption or key-derivation algorithm")]
    UnsupportedPfxAlgorithm,
    #[error("PKCS#12 archive is encrypted with PBES2 and 3DES, which is not accepted")]
    Pbes2TripleDes,
    #[error("PKCS#12 archive has no password integrity check (MAC)")]
    MissingMac,
    #[error("PKCS#12 archive contains more than one private key")]
    SeveralPrivateKeys,
    #[error("PKCS#12 archive exceeds the maximum allowed key-derivation iteration limit")]
    ExcessiveKdfWork,
    #[error("certificate opener is busy; try again shortly")]
    Busy,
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
    #[error("invalid XML input at line {line}, column {col}")]
    XmlParseFailed { line: u32, col: u32 },
    #[error("XML document structure is not supported for whole-document signing")]
    UnsupportedXmlStructure,
    #[error("invalid XML target Id")]
    InvalidXmlId,
    #[error("duplicate XML elements share the target Id")]
    DuplicateXmlId,
    #[error("XML element with the target Id was not found")]
    XmlElementNotFound,
    #[error("target XML element already has an enveloped XMLDSig Signature for the same reference URI")]
    AlreadySigned,
    #[error("cryptographic signing failed")]
    SigningFailed,
}

impl CertificateError {
    /// Text for the person who sent a file that has to be exported again; `None` for every other error.
    pub fn refusal_message(&self) -> Option<&'static str> {
        match self {
            Self::SeveralPrivateKeys => Some(
                "Este arquivo .pfx/.p12 tem mais de uma chave privada. Exporte novamente só o certificado que será usado e envie o novo arquivo.",
            ),
            Self::MissingMac => Some(
                "Este arquivo .pfx/.p12 não tem a verificação de integridade por senha. Exporte o certificado novamente, com senha, e envie o novo arquivo.",
            ),
            Self::Pbes2TripleDes => Some(
                "Este arquivo .pfx/.p12 usa um formato de criptografia 3DES que não é aceito. Exporte o certificado novamente com criptografia AES (no Windows, AES256-SHA256) e envie o novo arquivo.",
            ),
            Self::UnsupportedPfxAlgorithm => Some(
                "Este arquivo .pfx/.p12 usa um formato de criptografia que não é aceito. Exporte o certificado novamente com criptografia AES (no Windows, AES256-SHA256) e envie o novo arquivo.",
            ),
            Self::ExcessiveKdfWork => Some(
                "Este arquivo .pfx/.p12 exige processamento demais para ser aberto. Exporte o certificado novamente com criptografia AES (no Windows, AES256-SHA256) e envie o novo arquivo.",
            ),
            _ => None,
        }
    }
}
