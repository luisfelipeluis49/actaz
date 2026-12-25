//! Server-side ICP-Brasil A1 `.pfx`/`.p12` inspection and e-CPF ownership validation (#457).
//!
//! Opens uploaded `.pfx`/`.p12` bytes ephemerally in memory via `src/services/certificates`
//! (`LoadedA1Certificate::open_async`), extracts holder CN, masked CPF, issuer, serial number,
//! validity dates, and leaf fingerprint, refuses e-CNPJ, expired/not-yet-valid, wrong PIN,
//! unreadable/oversized archives, members without a recorded CPF, and any other person's certificate.
//! Never logs or echoes passwords, raw CPFs, private keys, or uploaded file names.

use std::fmt;

use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::FilingCredential;
use crate::models::deadline_workflow::invalid;
use crate::services::certificates::{
    CertificateError, IcpBrasilTaxId, IcpBrasilViolation, LoadedA1Certificate, MAX_PFX_BYTES,
    SecretBytes as CertSecretBytes,
};
use crate::services::court_filing::credentials::crypto::SecretBytes;
use crate::services::court_filing::credentials::member_cpf::require_recorded_cpfs;
use crate::services::court_filing::credentials::store::MAX_PIN_CHARS;
use crate::services::court_filing::credentials::usage::decrypt_a1_material;

/// Non-secret certificate summary returned for lawyer confirmation before storing in Vault.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct InspectedA1Certificate {
    pub holder_cn: String,
    pub cpf_masked: String,
    pub issuer_cn: Option<String>,
    pub serial_number: String,
    pub not_before: Timestamp,
    pub not_after: Timestamp,
    pub fingerprint_sha256: String,
}

impl fmt::Debug for InspectedA1Certificate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InspectedA1Certificate")
            .field("holder_cn", &"[REDACTED]")
            .field("cpf_masked", &"[REDACTED]")
            .field("issuer_cn", &self.issuer_cn)
            .field("serial_number", &self.serial_number)
            .field("not_before", &self.not_before)
            .field("not_after", &self.not_after)
            .field("fingerprint_sha256", &self.fingerprint_sha256)
            .finish()
    }
}

/// Opens and validates an uploaded A1 `.pfx`/`.p12` against ICP-Brasil e-CPF rules and the CPF an
/// administrator recorded for the authenticated member, without persisting anything.
pub async fn inspect_a1_for_member(
    firm_id: i64,
    user_id: i64,
    pfx_bytes: &SecretBytes,
    pin: &SecretBytes,
) -> laravel::Result<InspectedA1Certificate> {
    let (inspected, _) = inspect_own_a1(firm_id, user_id, pfx_bytes, pin).await?;
    Ok(inspected)
}

/// Also returns the CPF of the holder, so that the storing transaction can compare it once more.
pub(super) async fn inspect_own_a1(
    firm_id: i64,
    user_id: i64,
    pfx_bytes: &SecretBytes,
    pin: &SecretBytes,
) -> laravel::Result<(InspectedA1Certificate, String)> {
    validate_raw_a1_limits(pfx_bytes, pin)?;
    let member_cpfs = require_recorded_cpfs(firm_id, user_id).await?;
    let cert = open_a1_ephemeral(pfx_bytes, pin).await?;
    let info = cert.info();
    let cpf_digits = require_personal_ecpf(&info.tax_id)?;
    member_cpfs.require_match(cpf_digits)?;
    let inspected = InspectedA1Certificate {
        holder_cn: sanitize_holder_cn(&info.holder_cn, cpf_digits),
        cpf_masked: mask_cpf(cpf_digits),
        issuer_cn: info.issuer_cn.as_deref().map(|s| truncate_chars(s.trim(), 255)),
        serial_number: truncate_chars(info.serial_number.trim(), 120),
        not_before: info.not_before,
        not_after: info.not_after,
        fingerprint_sha256: info.leaf_fingerprint_sha256.clone(),
    };
    Ok((inspected, cpf_digits.to_string()))
}

/// The CPF inside a stored certificate, or `None` when the file cannot be opened any more or has expired. Its key is
/// not used and nothing is signed.
pub(super) async fn holder_cpf_of_stored(credential: &FilingCredential) -> laravel::Result<Option<String>> {
    let Ok((pfx, pin)) = decrypt_a1_material(credential) else {
        return Ok(None);
    };
    let pfx = CertSecretBytes::from_slice(pfx.as_slice());
    let pin = CertSecretBytes::from_slice(pin.as_slice());
    match LoadedA1Certificate::open_async(pfx, pin, laravel::now().timestamp()).await {
        Ok(cert) => Ok(require_personal_ecpf(&cert.info().tax_id).ok().map(str::to_owned)),
        Err(CertificateError::Busy) => Err(invalid(
            "cpf",
            "O leitor de certificados está ocupado no momento. Aguarde alguns instantes e tente novamente.",
        )),
        Err(_) => Ok(None),
    }
}

fn validate_raw_a1_limits(pfx_bytes: &SecretBytes, pin: &SecretBytes) -> laravel::Result<()> {
    if pfx_bytes.is_empty() || pfx_bytes.len() > MAX_PFX_BYTES {
        return Err(invalid("pfx", "Envie um arquivo .pfx/.p12 válido (até 64 KB)."));
    }
    let pin_str = pin
        .as_str()
        .map_err(|_| invalid("pin", "Senha/PIN do certificado inválida."))?;
    let pin_chars = pin_str.chars().count();
    if pin_chars == 0 || pin_chars > MAX_PIN_CHARS {
        return Err(invalid(
            "pin",
            "Informe a senha/PIN do certificado (1 a 128 caracteres).",
        ));
    }
    Ok(())
}

async fn open_a1_ephemeral(pfx_bytes: &SecretBytes, pin: &SecretBytes) -> laravel::Result<LoadedA1Certificate> {
    let pfx_buf = CertSecretBytes::from_slice(pfx_bytes.as_slice());
    let pin_buf = CertSecretBytes::from_slice(pin.as_slice());
    LoadedA1Certificate::open_async(pfx_buf, pin_buf, laravel::now().timestamp())
        .await
        .map_err(map_enrollment_cert_error)
}

fn require_personal_ecpf(tax_id: &IcpBrasilTaxId) -> laravel::Result<&str> {
    match tax_id {
        IcpBrasilTaxId::Cpf(digits) => Ok(digits.as_str()),
        IcpBrasilTaxId::Cnpj(_) => Err(invalid(
            "pfx",
            "Certificado de pessoa jurídica (e-CNPJ) não é aceito. Cadastre apenas o seu certificado pessoal (e-CPF).",
        )),
    }
}

fn map_enrollment_cert_error(err: CertificateError) -> laravel::Error {
    match err {
        CertificateError::WrongPassword => invalid(
            "pin",
            "Senha/PIN do certificado incorreta. Verifique e tente novamente.",
        ),
        CertificateError::Expired { .. } => {
            invalid("pfx", "Este certificado A1 está expirado e não pode ser cadastrado.")
        }
        CertificateError::NotYetValid { .. } => invalid(
            "pfx",
            "Este certificado A1 ainda não entrou em vigência e não pode ser cadastrado.",
        ),
        CertificateError::PfxTooLarge { .. } => invalid("pfx", "O arquivo do certificado A1 deve ter no máximo 64 KB."),
        CertificateError::Busy => invalid(
            "pfx",
            "Serviço de leitura de certificados ocupado no momento. Tente novamente em instantes.",
        ),
        CertificateError::NotIcpBrasil(IcpBrasilViolation::MissingTaxIdExtension) => {
            invalid("pfx", "O certificado não contém identificação ICP-Brasil (e-CPF).")
        }
        CertificateError::NotIcpBrasil(_) => invalid(
            "pfx",
            "O certificado não atende ao padrão ICP-Brasil A1 para assinatura digital.",
        ),
        other => invalid(
            "pfx",
            other.refusal_message().unwrap_or(
                "Não foi possível ler o arquivo .pfx/.p12. Verifique se o arquivo é um certificado A1 válido.",
            ),
        ),
    }
}

/// Strips any embedded raw CPF digits from an ICP-Brasil CN (e.g. `"ANA SOUZA:12345678901"` ->
/// `"ANA SOUZA"`) so the raw CPF is never echoed in API responses or stored unmasked (#457).
fn sanitize_holder_cn(raw: &str, cpf_digits: &str) -> String {
    let cleaned = raw.replace(cpf_digits, "");
    let trimmed = cleaned.trim().trim_end_matches([':', '-', ' ']).trim();
    if trimmed.is_empty() {
        return "Titular e-CPF".to_string();
    }
    truncate_chars(trimmed, 255)
}

fn mask_cpf(digits: &str) -> String {
    let suffix = digits.get(digits.len().saturating_sub(2)..).unwrap_or("**");
    format!("***.***.***-{suffix}")
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}
