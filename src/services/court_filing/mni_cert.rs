//! ICP-Brasil A1 certificate bridge for PJe MNI 2.2.2 mTLS identity and document signing (#436, ADR 0079).
//!
//! Connects `services::court_filing` directly to the shared `services::certificates` module
//! (`LoadedA1Certificate::open_async`, `build_reqwest_identity`, `sign_cms_detached_at`) without
//! touching disk or exposing key material in logs or errors.

use base64::Engine;
use laravel::http::client::reqwest;
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::services::certificates::{
    CertificateError, IcpBrasilTaxId, LoadedA1Certificate, MAX_PFX_BYTES, SecretBytes as CertSecretBytes,
    build_reqwest_identity, sign_cms_detached_at,
};
use crate::services::court_filing::BoxFuture;
use crate::services::court_filing::credentials::SecretBytes;

/// Detached ICP-Brasil signature metadata populated into MNI 2.2.2 `<inter:assinatura>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetachedDocumentSignature {
    pub signature_b64: String,
    pub signed_at_mni: String,
    pub cert_chain_pem: String,
}

/// Batch signing output for a single MNI 2.2.2 package submission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedA1Batch {
    pub manifestante_id: Option<String>,
    pub signatures: Vec<DetachedDocumentSignature>,
}

/// Boundary between `court_filing` MNI transport and ICP-Brasil A1 PKCS#12 operations.
pub trait MniCertificateProvider: Send + Sync {
    /// Unpacks an A1 `.pfx`/`.p12` + PIN into an ephemeral `reqwest::Identity` for mutual TLS.
    fn prepare_mtls_identity<'a>(
        &'a self,
        pfx: &'a SecretBytes,
        pin: &'a SecretBytes,
    ) -> BoxFuture<'a, Result<Option<reqwest::Identity>, &'static str>>;

    /// Unpacks the A1 `.pfx`/`.p12` once and produces detached PKCS#7/CMS signatures for every document.
    fn sign_documents<'a>(
        &'a self,
        pfx: &'a SecretBytes,
        pin: &'a SecretBytes,
        documents: &'a [&'a [u8]],
        signed_at_mni: &'a str,
    ) -> BoxFuture<'a, Result<SignedA1Batch, &'static str>>;
}

/// Production A1 certificate provider backed by `crate::services::certificates`.
#[derive(Clone, Copy, Debug, Default)]
pub struct IcpBrasilA1CertificateProvider;

impl MniCertificateProvider for IcpBrasilA1CertificateProvider {
    fn prepare_mtls_identity<'a>(
        &'a self,
        pfx: &'a SecretBytes,
        pin: &'a SecretBytes,
    ) -> BoxFuture<'a, Result<Option<reqwest::Identity>, &'static str>> {
        Box::pin(async move {
            let cert = open_a1_certificate(pfx, pin).await?;
            let identity = tokio::task::spawn_blocking(move || build_reqwest_identity(&cert))
                .await
                .map_err(|_| "invalid_mtls_identity")?
                .map_err(map_certificate_error)?;
            Ok(Some(identity))
        })
    }

    fn sign_documents<'a>(
        &'a self,
        pfx: &'a SecretBytes,
        pin: &'a SecretBytes,
        documents: &'a [&'a [u8]],
        signed_at_mni: &'a str,
    ) -> BoxFuture<'a, Result<SignedA1Batch, &'static str>> {
        Box::pin(async move {
            let cert = open_a1_certificate(pfx, pin).await?;
            let docs_owned: Vec<SecretBytes> = documents.iter().map(|b| SecretBytes::new(b.to_vec())).collect();
            let signed_at = signed_at_mni.to_string();
            // Read here: `laravel::now()` panics on a blocking thread.
            let signing_time = laravel::now().timestamp();
            tokio::task::spawn_blocking(move || sign_documents_blocking(cert, docs_owned, signed_at, signing_time))
                .await
                .map_err(|_| "a1_sign_failed")?
        })
    }
}

fn sign_documents_blocking(
    cert: LoadedA1Certificate,
    documents: Vec<SecretBytes>,
    signed_at_mni: String,
    signing_time: Timestamp,
) -> Result<SignedA1Batch, &'static str> {
    let cert_chain_pem = encode_cert_chain_pem(&cert);
    let manifestante_id = Some(cert.info().tax_id.digits().to_string());
    let mut signatures = Vec::with_capacity(documents.len());
    for doc in &documents {
        let cms_der = sign_cms_detached_at(&cert, doc.as_slice(), signing_time).map_err(map_certificate_error)?;
        signatures.push(DetachedDocumentSignature {
            signature_b64: base64::engine::general_purpose::STANDARD.encode(cms_der),
            signed_at_mni: signed_at_mni.clone(),
            cert_chain_pem: cert_chain_pem.clone(),
        });
    }
    drop(documents);
    drop(cert);
    Ok(SignedA1Batch {
        manifestante_id,
        signatures,
    })
}

async fn open_a1_certificate(pfx: &SecretBytes, pin: &SecretBytes) -> Result<LoadedA1Certificate, &'static str> {
    if pfx.is_empty() || pfx.len() > MAX_PFX_BYTES {
        return Err("invalid_a1_certificate");
    }
    let pfx_buf = CertSecretBytes::from_slice(pfx.as_slice());
    let pin_buf = CertSecretBytes::from_slice(pin.as_slice());
    let cert = LoadedA1Certificate::open_async(pfx_buf, pin_buf, laravel::now().timestamp())
        .await
        .map_err(map_certificate_error)?;
    if matches!(cert.info().tax_id, IcpBrasilTaxId::Cnpj(_)) {
        return Err("a1_cnpj_not_allowed");
    }
    Ok(cert)
}

fn encode_cert_chain_pem(cert: &LoadedA1Certificate) -> String {
    let mut pem = String::new();
    append_cert_pem(&mut pem, &cert.info().leaf_der);
    for ca_der in &cert.info().chain_der {
        append_cert_pem(&mut pem, ca_der);
    }
    pem
}

fn append_cert_pem(out: &mut String, der: &[u8]) {
    let b64 = base64::engine::general_purpose::STANDARD.encode(der);
    out.push_str("-----BEGIN CERTIFICATE-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        if let Ok(line) = std::str::from_utf8(chunk) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str("-----END CERTIFICATE-----\n");
}

/// Every certificate reading slot is taken: nothing is wrong with the certificate and nothing was sent.
pub const CERTIFICATE_READER_BUSY: &str = "certificate_reader_busy";

/// The certificate belongs to another person than the member who files with it.
pub const CERTIFICATE_CPF_MISMATCH: &str = "certificate_cpf_mismatch";
/// No administrator recorded the CPF of the member, so nobody knows whose certificate it should be.
pub const CERTIFICATE_CPF_NOT_RECORDED: &str = "certificate_cpf_not_recorded";

fn map_certificate_error(err: CertificateError) -> &'static str {
    match err {
        CertificateError::WrongPassword => "a1_wrong_pin",
        CertificateError::Expired { .. } => "a1_certificate_expired",
        CertificateError::NotYetValid { .. } => "a1_certificate_not_yet_valid",
        CertificateError::NotIcpBrasil(_) => "a1_not_icp_brasil",
        CertificateError::SeveralPrivateKeys => "a1_several_private_keys",
        CertificateError::MissingMac => "a1_missing_mac",
        CertificateError::Pbes2TripleDes => "a1_pbes2_triple_des",
        CertificateError::TlsIdentityFailed => "invalid_mtls_identity",
        CertificateError::SigningFailed => "a1_sign_failed",
        CertificateError::Busy => CERTIFICATE_READER_BUSY,
        _ => "invalid_a1_certificate",
    }
}

/// Why the stored A1 certificate could not be used, in words for the lawyer. Nothing was sent in any of these cases.
pub fn a1_certificate_failure_message(error_code: &str) -> Option<&'static str> {
    let message = match error_code {
        "a1_wrong_pin" => {
            "A senha do certificado A1 cadastrado está incorreta. Atualize o certificado em Certificados de peticionamento e tente novamente; nada foi enviado ao tribunal."
        }
        "a1_certificate_expired" => {
            "O certificado A1 cadastrado está expirado. Cadastre um novo e-CPF em Certificados de peticionamento; nada foi enviado ao tribunal."
        }
        "a1_certificate_not_yet_valid" => {
            "O certificado A1 cadastrado ainda não está vigente; nada foi enviado ao tribunal."
        }
        "a1_cnpj_not_allowed" => {
            "Certificados de pessoa jurídica (e-CNPJ) não são aceitos. Cadastre seu e-CPF pessoal; nada foi enviado ao tribunal."
        }
        "a1_several_private_keys" => {
            "O arquivo do certificado A1 cadastrado tem mais de uma chave privada. Exporte novamente só o seu e-CPF e cadastre-o em Certificados de peticionamento; nada foi enviado ao tribunal."
        }
        "a1_missing_mac" => {
            "O arquivo do certificado A1 cadastrado não tem a verificação de integridade por senha. Exporte o certificado novamente, com senha, e cadastre-o em Certificados de peticionamento; nada foi enviado ao tribunal."
        }
        "a1_pbes2_triple_des" => {
            "O arquivo do certificado A1 cadastrado usa um formato de criptografia 3DES que não é aceito. Exporte o certificado novamente com criptografia AES e cadastre-o em Certificados de peticionamento; nada foi enviado ao tribunal."
        }
        "invalid_a1_certificate" => {
            "Não foi possível ler o arquivo do certificado A1 cadastrado. Exporte o certificado novamente com criptografia AES e cadastre-o em Certificados de peticionamento; nada foi enviado ao tribunal."
        }
        CERTIFICATE_CPF_MISMATCH => {
            "O CPF do certificado A1 não é o CPF registrado para você neste escritório; nada foi enviado ao tribunal. Peça a um administrador que confira o registro ou revogue o certificado e cadastre o seu próprio e-CPF."
        }
        CERTIFICATE_CPF_NOT_RECORDED => {
            "Seu CPF ainda não está registrado neste escritório; nada foi enviado ao tribunal. Peça a um administrador que o registre em Certificados de peticionamento e tente novamente."
        }
        CERTIFICATE_READER_BUSY => {
            "O leitor de certificados está ocupado no momento. Aguarde alguns instantes e tente novamente; nada foi enviado ao tribunal."
        }
        _ => return None,
    };
    Some(message)
}

/// Deterministic offline test double for tests using synthetic `.pfx` fixtures.
#[derive(Clone, Debug)]
pub struct FakeMniCertificateProvider {
    pub fail_mtls: bool,
    pub fail_sign: bool,
    /// The CPF it reads from any file. The default is the one of the certificates that tests generate.
    pub holder_cpf: &'static str,
}

impl Default for FakeMniCertificateProvider {
    fn default() -> Self {
        Self {
            fail_mtls: false,
            fail_sign: false,
            holder_cpf: "99988877766",
        }
    }
}

impl MniCertificateProvider for FakeMniCertificateProvider {
    fn prepare_mtls_identity<'a>(
        &'a self,
        pfx: &'a SecretBytes,
        pin: &'a SecretBytes,
    ) -> BoxFuture<'a, Result<Option<reqwest::Identity>, &'static str>> {
        Box::pin(async move {
            if self.fail_mtls || pfx.is_empty() || pin.is_empty() {
                return Err("invalid_a1_certificate");
            }
            Ok(None)
        })
    }

    fn sign_documents<'a>(
        &'a self,
        pfx: &'a SecretBytes,
        pin: &'a SecretBytes,
        documents: &'a [&'a [u8]],
        signed_at_mni: &'a str,
    ) -> BoxFuture<'a, Result<SignedA1Batch, &'static str>> {
        Box::pin(async move {
            if self.fail_sign || pfx.is_empty() || pin.is_empty() {
                return Err("a1_sign_failed");
            }
            let signatures = documents
                .iter()
                .map(|doc| DetachedDocumentSignature {
                    signature_b64: base64::engine::general_purpose::STANDARD.encode(Sha256::digest(doc)),
                    signed_at_mni: signed_at_mni.to_string(),
                    cert_chain_pem: "-----BEGIN CERTIFICATE-----\nTESTCERT\n-----END CERTIFICATE-----\n".to_string(),
                })
                .collect();
            Ok(SignedA1Batch {
                manifestante_id: Some(self.holder_cpf.to_owned()),
                signatures,
            })
        })
    }
}
