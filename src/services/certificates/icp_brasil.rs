//! X.509 v3 metadata extraction and ICP-Brasil A1 shape validation (#439, #436).
//!
//! Validates certificate shape (X.509 v3, non-CA end-entity, `KeyUsage::DigitalSignature`),
//! owner CPF/CNPJ in ICP-Brasil SubjectAltName OtherName (`2.16.76.1.3.1` / `2.16.76.1.3.3`),
//! and validity dates. Does NOT verify the ICP-Brasil trust chain or CRL/OCSP revocation;
//! the receiving tax authority or court portal validates chain trust and revocation.

use std::fmt;

use const_oid::ObjectIdentifier;
use const_oid::db::rfc4519::CN;
use der::asn1::{Ia5StringRef, OctetStringRef, PrintableStringRef, Utf8StringRef};
use der::{Decode, Encode};
use laravel::time::Timestamp;
use serde::Serialize;
use sha2::{Digest, Sha256};
use x509_cert::Certificate;
use x509_cert::certificate::Version;
use x509_cert::ext::pkix::name::GeneralName;
use x509_cert::ext::pkix::{
    AuthorityKeyIdentifier, BasicConstraints, KeyUsage, KeyUsages, SubjectAltName, SubjectKeyIdentifier,
};
use x509_cert::name::Name;

use super::error::{CertificateError, IcpBrasilViolation};

/// ICP-Brasil OID for individual taxpayer data (e-CPF): DDMMAAAA + CPF(11) + NIS(11) + RG(15) + UF(6).
pub const OID_ICP_BRASIL_PF_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.76.1.3.1");

/// ICP-Brasil OID for corporate taxpayer ID (e-CNPJ): 14 numeric CNPJ digits.
pub const OID_ICP_BRASIL_CNPJ: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.76.1.3.3");

/// Tax identifier carried inside an ICP-Brasil SubjectAltName OtherName extension.
/// Redacted in `Debug` so CPF/CNPJ digits never leak into logs or panic traces.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "digits", rename_all = "snake_case")]
pub enum IcpBrasilTaxId {
    Cpf(String),
    Cnpj(String),
}

impl fmt::Debug for IcpBrasilTaxId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cpf(_) => f.write_str("Cpf([REDACTED])"),
            Self::Cnpj(_) => f.write_str("Cnpj([REDACTED])"),
        }
    }
}

impl IcpBrasilTaxId {
    pub fn as_cpf(&self) -> Option<&str> {
        match self {
            Self::Cpf(digits) => Some(digits),
            Self::Cnpj(_) => None,
        }
    }

    pub fn as_cnpj(&self) -> Option<&str> {
        match self {
            Self::Cnpj(digits) => Some(digits),
            Self::Cpf(_) => None,
        }
    }

    pub fn digits(&self) -> &str {
        match self {
            Self::Cpf(digits) | Self::Cnpj(digits) => digits,
        }
    }
}

/// Metadata parsed from an ICP-Brasil A1 certificate and its chain.
/// `Debug` redacts holder name and tax identifier to avoid leaking PII into logs.
#[derive(Clone, PartialEq, Eq)]
pub struct CertificateInfo {
    pub holder_cn: String,
    pub issuer_cn: Option<String>,
    pub serial_number: String,
    pub not_before: Timestamp,
    pub not_after: Timestamp,
    pub tax_id: IcpBrasilTaxId,
    pub leaf_fingerprint_sha256: String,
    pub leaf_der: Vec<u8>,
    pub chain_der: Vec<Vec<u8>>,
}

impl fmt::Debug for CertificateInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CertificateInfo")
            .field("holder_cn", &"[REDACTED]")
            .field("issuer_cn", &self.issuer_cn)
            .field("serial_number", &self.serial_number)
            .field("not_before", &self.not_before)
            .field("not_after", &self.not_after)
            .field("tax_id", &self.tax_id)
            .field("leaf_fingerprint_sha256", &self.leaf_fingerprint_sha256)
            .field("chain_len", &self.chain_der.len())
            .finish()
    }
}

impl CertificateInfo {
    pub fn cpf(&self) -> Option<&str> {
        self.tax_id.as_cpf()
    }

    pub fn cnpj(&self) -> Option<&str> {
        self.tax_id.as_cnpj()
    }

    /// Validates that the certificate is valid at `now`.
    pub fn check_validity(&self, now: Timestamp) -> Result<(), CertificateError> {
        if now < self.not_before {
            return Err(CertificateError::NotYetValid {
                not_before: self.not_before,
            });
        }
        if now > self.not_after {
            return Err(CertificateError::Expired {
                not_after: self.not_after,
            });
        }
        Ok(())
    }
}

/// Parses and validates an ICP-Brasil end-entity X.509 v3 certificate shape and attaches its chain.
pub fn parse_icp_brasil_certificate(
    leaf_der: Vec<u8>,
    chain_der: Vec<Vec<u8>>,
) -> Result<CertificateInfo, CertificateError> {
    let cert = Certificate::from_der(&leaf_der).map_err(|_| CertificateError::InvalidCertificate)?;
    validate_icp_brasil_shape(&cert)?;
    let tax_id = extract_icp_brasil_tax_id(&cert)?;
    let tbs = cert.tbs_certificate();
    let not_before = x509_time_to_timestamp(tbs.validity().not_before)?;
    let not_after = x509_time_to_timestamp(tbs.validity().not_after)?;
    let holder_cn = extract_common_name(tbs.subject()).unwrap_or_else(|| tbs.subject().to_string());
    let issuer_cn = extract_common_name(tbs.issuer());
    let serial_number = hex::encode_upper(tbs.serial_number().as_bytes());
    let leaf_fingerprint_sha256 = hex::encode(Sha256::digest(&leaf_der));

    Ok(CertificateInfo {
        holder_cn,
        issuer_cn,
        serial_number,
        not_before,
        not_after,
        tax_id,
        leaf_fingerprint_sha256,
        leaf_der,
        chain_der,
    })
}

/// Returns the DER-encoded SubjectPublicKeyInfo of an X.509 certificate for key-pair matching.
pub(crate) fn extract_spki_der(cert_der: &[u8]) -> Result<Vec<u8>, CertificateError> {
    let cert = Certificate::from_der(cert_der).map_err(|_| CertificateError::InvalidCertificate)?;
    cert.tbs_certificate()
        .subject_public_key_info()
        .to_der()
        .map_err(|_| CertificateError::InvalidCertificate)
}

/// Returns true if the DER-encoded X.509 certificate has `BasicConstraints.ca == true`.
pub fn is_ca_certificate(der: &[u8]) -> bool {
    let Ok(cert) = Certificate::from_der(der) else {
        return false;
    };
    cert.tbs_certificate()
        .get_extension::<BasicConstraints>()
        .ok()
        .flatten()
        .is_some_and(|(_, bc)| bc.ca)
}

/// Picks the certificate to use among those issued for the key: a person's or company's before a certificate
/// authority's, then one that is valid at `now`, then the one that expires last. The first one in the file wins a tie.
pub(crate) fn preferred_certificate_position(certs: &[Vec<u8>], key_spki: &[u8], now: Timestamp) -> Option<usize> {
    certs
        .iter()
        .enumerate()
        .filter_map(|(pos, der)| Some((pos, validity_rank(der, key_spki, now)?)))
        .reduce(|best, next| if next.1 > best.1 { next } else { best })
        .map(|(pos, _)| pos)
}

/// `(not a CA, valid at now, expiry)` of a certificate issued for `key_spki`, or `None` for any other certificate.
fn validity_rank(cert_der: &[u8], key_spki: &[u8], now: Timestamp) -> Option<(bool, bool, Timestamp)> {
    let cert = Certificate::from_der(cert_der).ok()?;
    let tbs = cert.tbs_certificate();
    if tbs.subject_public_key_info().to_der().ok()? != key_spki {
        return None;
    }
    let not_before = x509_time_to_timestamp(tbs.validity().not_before).ok()?;
    let not_after = x509_time_to_timestamp(tbs.validity().not_after).ok()?;
    let end_entity = !is_ca_certificate(cert_der);
    Some((end_entity, (not_before..=not_after).contains(&now), not_after))
}

/// Orders `candidates` into `intermediate(s) -> root`, following each certificate to its issuer from `leaf_der`.
/// Unrelated certificates that do not link into the leaf's issuer chain are omitted.
pub(crate) fn order_certificate_chain(leaf_der: &[u8], candidates: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    let Some(mut current) = ChainLink::parse(leaf_der) else {
        return Vec::new();
    };
    let mut pool: Vec<(ChainLink, Vec<u8>)> = candidates
        .into_iter()
        .filter_map(|der| Some((ChainLink::parse(&der)?, der)))
        .collect();
    let mut ordered = Vec::new();
    while current.issuer != current.subject {
        let Some(pos) = current.issuer_position(&pool) else {
            break;
        };
        let (link, der) = pool.remove(pos);
        ordered.push(der);
        current = link;
    }
    ordered
}

/// What links a certificate to its issuer: the names and, when the certificates carry them, the key identifiers.
struct ChainLink {
    subject: Vec<u8>,
    issuer: Vec<u8>,
    subject_key_id: Option<Vec<u8>>,
    issuer_key_id: Option<Vec<u8>>,
}

impl ChainLink {
    fn parse(cert_der: &[u8]) -> Option<Self> {
        let cert = Certificate::from_der(cert_der).ok()?;
        let tbs = cert.tbs_certificate();
        let subject_key = tbs.get_extension::<SubjectKeyIdentifier>().ok().flatten();
        let issuer_key = tbs.get_extension::<AuthorityKeyIdentifier>().ok().flatten();
        Some(Self {
            subject: tbs.subject().to_der().ok()?,
            issuer: tbs.issuer().to_der().ok()?,
            subject_key_id: subject_key.map(|(_, id)| id.0.as_bytes().to_vec()),
            issuer_key_id: issuer_key
                .and_then(|(_, id)| id.key_identifier)
                .map(|id| id.as_bytes().to_vec()),
        })
    }

    /// CA certificates may share a name. One with the right key identifier comes first, then one that cannot be
    /// compared because an identifier is missing. One with another identifier is a different CA.
    fn issuer_position(&self, pool: &[(Self, Vec<u8>)]) -> Option<usize> {
        let same_name = |candidate: &Self| candidate.subject == self.issuer;
        let same_key =
            |candidate: &Self| self.issuer_key_id.is_some() && candidate.subject_key_id == self.issuer_key_id;
        let not_comparable = |candidate: &Self| self.issuer_key_id.is_none() || candidate.subject_key_id.is_none();
        pool.iter()
            .position(|(link, _)| same_name(link) && same_key(link))
            .or_else(|| {
                pool.iter()
                    .position(|(link, _)| same_name(link) && not_comparable(link))
            })
    }
}

fn validate_icp_brasil_shape(cert: &Certificate) -> Result<(), CertificateError> {
    let tbs = cert.tbs_certificate();
    if tbs.version() != Version::V3 {
        return Err(IcpBrasilViolation::NotX509V3.into());
    }
    let is_ca = tbs
        .get_extension::<BasicConstraints>()
        .map_err(|_| CertificateError::InvalidCertificate)?
        .is_some_and(|(_, bc)| bc.ca);
    if is_ca {
        return Err(IcpBrasilViolation::CertificateAuthorityNotAllowed.into());
    }
    let has_sig = tbs
        .get_extension::<KeyUsage>()
        .map_err(|_| CertificateError::InvalidCertificate)?
        .is_some_and(|(_, ku)| ku.0.contains(KeyUsages::DigitalSignature));
    if !has_sig {
        return Err(IcpBrasilViolation::MissingDigitalSignatureKeyUsage.into());
    }
    Ok(())
}

fn extract_icp_brasil_tax_id(cert: &Certificate) -> Result<IcpBrasilTaxId, CertificateError> {
    let Some((_, san)) = cert
        .tbs_certificate()
        .get_extension::<SubjectAltName>()
        .map_err(|_| CertificateError::InvalidCertificate)?
    else {
        return Err(IcpBrasilViolation::MissingTaxIdExtension.into());
    };
    let mut found_cpf: Option<String> = None;
    for name in san.0.iter() {
        let GeneralName::OtherName(other) = name else { continue };
        if other.type_id == OID_ICP_BRASIL_CNPJ
            && let Some(cnpj) = decode_cnpj_other_name(&other.value)
        {
            return Ok(IcpBrasilTaxId::Cnpj(cnpj));
        }
        if other.type_id == OID_ICP_BRASIL_PF_DATA && found_cpf.is_none() {
            found_cpf = decode_cpf_other_name(&other.value);
        }
    }
    found_cpf
        .map(IcpBrasilTaxId::Cpf)
        .ok_or_else(|| IcpBrasilViolation::MissingTaxIdExtension.into())
}

fn decode_cnpj_other_name(any: &der::Any) -> Option<String> {
    let raw = decode_other_name_text(any)?;
    crate::support::br_documents::parse_cnpj(&raw)
}

fn decode_cpf_other_name(any: &der::Any) -> Option<String> {
    let raw = decode_other_name_text(any)?;
    if let Some(slice) = raw.get(8..19)
        && slice.bytes().all(|b| b.is_ascii_digit())
    {
        return Some(slice.to_owned());
    }
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    (digits.len() == 11).then_some(digits)
}

fn decode_other_name_text(any: &der::Any) -> Option<String> {
    if let Ok(s) = Utf8StringRef::try_from(any) {
        return Some(s.as_str().to_owned());
    }
    if let Ok(s) = PrintableStringRef::try_from(any) {
        return Some(s.as_str().to_owned());
    }
    if let Ok(s) = Ia5StringRef::try_from(any) {
        return Some(s.as_str().to_owned());
    }
    let octets: &OctetStringRef = any.try_into().ok()?;
    String::from_utf8(octets.as_bytes().to_vec()).ok()
}

fn extract_common_name(name: &Name) -> Option<String> {
    for atv in name.iter() {
        if atv.oid == CN {
            return decode_other_name_text(&atv.value);
        }
    }
    None
}

fn x509_time_to_timestamp(time: x509_cert::time::Time) -> Result<Timestamp, CertificateError> {
    let secs = i64::try_from(time.to_unix_duration().as_secs()).map_err(|_| CertificateError::InvalidCertificate)?;
    Timestamp::from_second(secs).map_err(|_| CertificateError::InvalidCertificate)
}

/// Returns the DER-encoded Issuer and SerialNumber bytes of `leaf_der` for CMS `SignerInfo`.
pub(crate) fn extract_issuer_and_serial_der(leaf_der: &[u8]) -> Result<(Vec<u8>, Vec<u8>), CertificateError> {
    let cert = Certificate::from_der(leaf_der).map_err(|_| CertificateError::InvalidCertificate)?;
    let issuer = cert
        .tbs_certificate()
        .issuer()
        .to_der()
        .map_err(|_| CertificateError::InvalidCertificate)?;
    let serial = cert
        .tbs_certificate()
        .serial_number()
        .to_der()
        .map_err(|_| CertificateError::InvalidCertificate)?;
    Ok((issuer, serial))
}
