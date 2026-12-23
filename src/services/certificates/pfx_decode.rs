//! Single-pass, strict-allowlist PKCS#12 decoder with cumulative KDF budgeting (#439, #436).
//!
//! Replaces `p12-keystore::Pkcs12Archive::from_pkcs12` in production code so that:
//! - every `ContentInfo` (`Data`, `EncryptedData`) and every `SafeBag` (`keyBag`,
//!   `pkcs8ShroudedKeyBag`, X.509 `certBag`, zero-cost `crlBag`) passes an explicit allowlist,
//!   refusing `secretBag`, nested `safeContentsBag`, and unknown types both at top level and
//!   inside decrypted `EncryptedData`;
//! - MAC, outer `EncryptedData`, and inner `pkcs8ShroudedKeyBag` share ONE cumulative KDF budget;
//! - each encrypted bag is decrypted at most once, directly into `SecretBytes`.

use const_oid::ObjectIdentifier;
use der::asn1::{OctetStringRef, UintRef};
use der::{AnyRef, Reader, SliceReader, TagNumber, Tagged};

use super::error::CertificateError;
use super::pfx::MAX_PFX_BYTES;
use super::pfx_pbe::{KdfBudget, decode_u64_der, decrypt_pbe_budgeted, verify_mac_budgeted};
use super::secret::SecretBytes;

const MAX_SAFE_BAGS: usize = 32;

const OID_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1");
const OID_ENCRYPTED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.6");

const OID_KEY_BAG: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.10.1.1");
const OID_PKCS8_SHROUDED_KEY_BAG: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.10.1.2");
const OID_CERT_BAG: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.10.1.3");
const OID_CRL_BAG: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.10.1.4");
const OID_CERT_TYPE_X509: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.22.1");

pub(crate) struct DecodedPkcs12 {
    pub keys: Vec<SecretBytes>,
    pub certs: Vec<Vec<u8>>,
}

/// Decodes a PKCS#12 v3 archive in a single pass under a cumulative KDF iteration budget.
pub(crate) fn decode_pkcs12_single_pass(pfx_bytes: &[u8], password: &str) -> Result<DecodedPkcs12, CertificateError> {
    let mut reader = SliceReader::new(pfx_bytes).map_err(|_| CertificateError::MalformedPfx)?;
    let (auth_safe_octets, mac_bytes) = parse_outer_pfx(&mut reader)?;
    let mut budget = KdfBudget::default();
    let has_mac = if let Some(mac) = mac_bytes {
        verify_mac_section(mac, auth_safe_octets, password, &mut budget)?;
        true
    } else {
        false
    };
    let mut out = DecodedPkcs12 {
        keys: Vec::new(),
        certs: Vec::new(),
    };
    let mut bag_count = 0usize;
    decode_authenticated_safe(
        auth_safe_octets,
        password,
        has_mac,
        &mut budget,
        &mut bag_count,
        &mut out,
    )?;
    Ok(out)
}

fn parse_outer_pfx<'a>(reader: &mut SliceReader<'a>) -> Result<(&'a [u8], Option<&'a [u8]>), CertificateError> {
    let result = reader
        .sequence(|seq| {
            let version: UintRef<'_> = seq.decode()?;
            if version.as_bytes() != [3] {
                return Err(DecodeErr::Cert(CertificateError::MalformedPfx));
            }
            let auth_safe = read_data_content_info(seq)?;
            let mac = if seq.is_finished() {
                None
            } else {
                Some(seq.tlv_bytes()?)
            };
            Ok((auth_safe, mac))
        })
        .map_err(into_cert_err)?;
    if !reader.is_finished() {
        return Err(CertificateError::MalformedPfx);
    }
    Ok(result)
}

fn verify_mac_section(
    mac_tlv: &[u8],
    auth_safe_octets: &[u8],
    password: &str,
    budget: &mut KdfBudget,
) -> Result<(), CertificateError> {
    let mut reader = SliceReader::new(mac_tlv).map_err(|_| CertificateError::MalformedPfx)?;
    let (digest_oid, digest, salt, iters) = reader
        .sequence(|mac| {
            let (oid, dig) = parse_digest_info(mac)?;
            let salt: &OctetStringRef = mac.decode()?;
            let iters = if mac.is_finished() { 1 } else { decode_u64_der(mac)? };
            Ok((oid, dig, salt.as_bytes(), iters))
        })
        .map_err(|_: der::Error| CertificateError::MalformedPfx)?;
    verify_mac_budgeted(digest_oid, salt, digest, iters, auth_safe_octets, password, budget)
}

fn parse_digest_info<'a>(reader: &mut SliceReader<'a>) -> Result<(ObjectIdentifier, &'a [u8]), der::Error> {
    reader.sequence(|di| {
        let oid = parse_alg_oid_only(di)?;
        let dig: &OctetStringRef = di.decode()?;
        Ok((oid, dig.as_bytes()))
    })
}

fn parse_alg_oid_only(reader: &mut SliceReader<'_>) -> Result<ObjectIdentifier, der::Error> {
    reader.sequence(|alg| {
        let oid: ObjectIdentifier = alg.decode()?;
        while !alg.is_finished() {
            let _ = alg.tlv_bytes()?;
        }
        Ok(oid)
    })
}

fn decode_authenticated_safe(
    bytes: &[u8],
    password: &str,
    has_mac: bool,
    budget: &mut KdfBudget,
    bag_count: &mut usize,
    out: &mut DecodedPkcs12,
) -> Result<(), CertificateError> {
    let mut reader = SliceReader::new(bytes).map_err(|_| CertificateError::MalformedPfx)?;
    reader
        .sequence(|safe| {
            while !safe.is_finished() {
                decode_safe_content_info(safe, password, has_mac, budget, bag_count, out)?;
            }
            Ok(())
        })
        .map_err(into_cert_err)
}

fn decode_safe_content_info(
    reader: &mut SliceReader<'_>,
    password: &str,
    has_mac: bool,
    budget: &mut KdfBudget,
    bag_count: &mut usize,
    out: &mut DecodedPkcs12,
) -> Result<(), DecodeErr> {
    reader.sequence(|ci| {
        let oid: ObjectIdentifier = ci.decode()?;
        if ci.is_finished() {
            return Ok(());
        }
        let inner = read_explicit_tag0_any(ci)?;
        if oid == OID_DATA {
            let octets: &OctetStringRef = inner.try_into()?;
            return decode_safe_contents(octets.as_bytes(), password, budget, bag_count, out);
        }
        if oid == OID_ENCRYPTED_DATA {
            return decode_encrypted_safe(inner.value(), password, has_mac, budget, bag_count, out);
        }
        Err(DecodeErr::Cert(CertificateError::UnsupportedPfxAlgorithm))
    })
}

struct EncryptedDataFields<'a> {
    alg_oid: ObjectIdentifier,
    params_der: &'a [u8],
    ciphertext: Option<&'a [u8]>,
}

fn decode_encrypted_safe(
    enc_data_value: &[u8],
    password: &str,
    has_mac: bool,
    budget: &mut KdfBudget,
    bag_count: &mut usize,
    out: &mut DecodedPkcs12,
) -> Result<(), DecodeErr> {
    let fields = parse_encrypted_data_fields(enc_data_value)?;
    let Some(ct) = fields.ciphertext else {
        super::pfx_pbe::validate_pbe_algorithm_only(fields.alg_oid, fields.params_der).map_err(DecodeErr::Cert)?;
        return Ok(());
    };
    let plain =
        decrypt_pbe_budgeted(fields.alg_oid, fields.params_der, ct, password, budget).map_err(DecodeErr::Cert)?;
    if plain.len() > MAX_PFX_BYTES {
        return Err(DecodeErr::Cert(CertificateError::PfxTooLarge {
            max_bytes: MAX_PFX_BYTES,
        }));
    }
    match decode_safe_contents(plain.as_slice(), password, budget, bag_count, out) {
        Err(DecodeErr::Der) if !has_mac => Err(DecodeErr::Cert(CertificateError::WrongPassword)),
        other => other,
    }
}

fn parse_encrypted_data_fields<'a>(bytes: &'a [u8]) -> Result<EncryptedDataFields<'a>, DecodeErr> {
    let mut reader = SliceReader::new(bytes)?;
    let version: UintRef<'_> = reader.decode()?;
    if version.as_bytes() != [0] {
        return Err(DecodeErr::Cert(CertificateError::MalformedPfx));
    }
    reader.sequence(|eci| {
        let content_type: ObjectIdentifier = eci.decode()?;
        if content_type != OID_DATA {
            return Err(DecodeErr::Cert(CertificateError::UnsupportedPfxAlgorithm));
        }
        let (alg_oid, params_der) = parse_algorithm_id(eci)?;
        let ciphertext = if eci.is_finished() {
            None
        } else {
            let ct_any: AnyRef<'a> = eci.decode()?;
            if ct_any.tag() != TagNumber(0).context_specific(false) {
                return Err(DecodeErr::Der);
            }
            Some(ct_any.value())
        };
        Ok(EncryptedDataFields {
            alg_oid,
            params_der,
            ciphertext,
        })
    })
}

fn decode_safe_contents(
    bytes: &[u8],
    password: &str,
    budget: &mut KdfBudget,
    bag_count: &mut usize,
    out: &mut DecodedPkcs12,
) -> Result<(), DecodeErr> {
    let mut reader = SliceReader::new(bytes)?;
    reader.sequence(|bags| {
        while !bags.is_finished() {
            *bag_count += 1;
            if *bag_count > MAX_SAFE_BAGS {
                return Err(DecodeErr::Cert(CertificateError::MalformedPfx));
            }
            decode_safe_bag(bags, password, budget, out)?;
        }
        Ok(())
    })
}

fn decode_safe_bag(
    reader: &mut SliceReader<'_>,
    password: &str,
    budget: &mut KdfBudget,
    out: &mut DecodedPkcs12,
) -> Result<(), DecodeErr> {
    reader.sequence(|bag| {
        let bag_id: ObjectIdentifier = bag.decode()?;
        let val_tlv = read_explicit_tag0_tlv(bag)?;
        while !bag.is_finished() {
            let _ = bag.tlv_bytes()?;
        }
        match bag_id {
            OID_KEY_BAG => out.keys.push(SecretBytes::from_slice(val_tlv)),
            OID_PKCS8_SHROUDED_KEY_BAG => {
                let key = decrypt_shrouded_key_bag(val_tlv, password, budget)?;
                out.keys.push(key);
            }
            OID_CERT_BAG => out.certs.push(parse_x509_cert_bag(val_tlv)?),
            OID_CRL_BAG => {}
            _ => return Err(DecodeErr::Cert(CertificateError::UnsupportedPfxAlgorithm)),
        }
        Ok(())
    })
}

fn decrypt_shrouded_key_bag(epki_tlv: &[u8], password: &str, budget: &mut KdfBudget) -> Result<SecretBytes, DecodeErr> {
    let mut reader = SliceReader::new(epki_tlv)?;
    let (alg_oid, params_der, ciphertext) = reader.sequence(|epki| {
        let (oid, params) = parse_algorithm_id(epki)?;
        let ct: &OctetStringRef = epki.decode()?;
        Ok::<_, DecodeErr>((oid, params, ct.as_bytes()))
    })?;
    decrypt_pbe_budgeted(alg_oid, params_der, ciphertext, password, budget).map_err(DecodeErr::Cert)
}

fn parse_x509_cert_bag(cert_bag_tlv: &[u8]) -> Result<Vec<u8>, DecodeErr> {
    let mut reader = SliceReader::new(cert_bag_tlv)?;
    reader.sequence(|cb| {
        let cert_id: ObjectIdentifier = cb.decode()?;
        if cert_id != OID_CERT_TYPE_X509 {
            return Err(DecodeErr::Cert(CertificateError::UnsupportedPfxAlgorithm));
        }
        let inner = read_explicit_tag0_any(cb)?;
        let octets: &OctetStringRef = inner.try_into()?;
        Ok(octets.as_bytes().to_vec())
    })
}

fn parse_algorithm_id<'a>(reader: &mut SliceReader<'a>) -> Result<(ObjectIdentifier, &'a [u8]), DecodeErr> {
    reader.sequence(|alg| {
        let oid: ObjectIdentifier = alg.decode()?;
        let params = if alg.is_finished() { &[][..] } else { alg.tlv_bytes()? };
        Ok((oid, params))
    })
}

fn read_data_content_info<'a>(reader: &mut SliceReader<'a>) -> Result<&'a [u8], DecodeErr> {
    reader.sequence(|ci| {
        let oid: ObjectIdentifier = ci.decode()?;
        if oid != OID_DATA {
            return Err(DecodeErr::Cert(CertificateError::MalformedPfx));
        }
        let inner = read_explicit_tag0_any(ci)?;
        let octets: &'a OctetStringRef = inner.try_into()?;
        Ok(octets.as_bytes())
    })
}

fn read_explicit_tag0_any<'a>(reader: &mut SliceReader<'a>) -> Result<AnyRef<'a>, DecodeErr> {
    let wrapper: AnyRef<'a> = reader.decode()?;
    if wrapper.tag() != TagNumber(0).context_specific(true) {
        return Err(DecodeErr::Der);
    }
    let mut inner = SliceReader::new(wrapper.value())?;
    Ok(inner.decode()?)
}

fn read_explicit_tag0_tlv<'a>(reader: &mut SliceReader<'a>) -> Result<&'a [u8], DecodeErr> {
    let wrapper: AnyRef<'a> = reader.decode()?;
    if wrapper.tag() != TagNumber(0).context_specific(true) {
        return Err(DecodeErr::Der);
    }
    Ok(wrapper.value())
}

enum DecodeErr {
    Der,
    Cert(CertificateError),
}

impl From<der::Error> for DecodeErr {
    fn from(_: der::Error) -> Self {
        Self::Der
    }
}

fn into_cert_err(err: DecodeErr) -> CertificateError {
    match err {
        DecodeErr::Der => CertificateError::MalformedPfx,
        DecodeErr::Cert(cert_err) => cert_err,
    }
}
