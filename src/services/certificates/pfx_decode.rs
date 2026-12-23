//! Single-pass, strict-allowlist PKCS#12 decoder with cumulative KDF budgeting (#439, #436).
//!
//! Replaces `p12-keystore::Pkcs12Archive::from_pkcs12` in production code so that:
//! - every `ContentInfo` (`Data`, `EncryptedData`) and every `SafeBag` (`keyBag`,
//!   `pkcs8ShroudedKeyBag`, X.509 `certBag`, zero-cost `crlBag`) passes an explicit allowlist,
//!   refusing `secretBag`, nested `safeContentsBag`, and unknown types both at top level and
//!   inside decrypted `EncryptedData`;
//! - MAC, outer `EncryptedData`, and inner `pkcs8ShroudedKeyBag` share ONE cumulative KDF budget;
//! - each encrypted bag is decrypted at most once, directly into `SecretBytes`;
//! - a file without a MAC and a file with a second private key are refused (#455).
//!
//! Each layer (the file, the `AuthenticatedSafe`, each `SafeContents`) is rewritten from BER to DER before it
//! is read (`pfx_ber.rs`). The MAC covers the `AuthenticatedSafe` bytes as they are in the file.

use std::borrow::Cow;

use const_oid::ObjectIdentifier;
use der::asn1::{OctetStringRef, UintRef};
use der::{AnyRef, Reader, SliceReader, TagNumber, Tagged};

use super::error::CertificateError;
use super::pfx_ber::first_element_to_der;
use super::pfx_pbe::{KdfBudget, decode_u64_der, decrypt_pbe_budgeted, parse_alg_oid_only, verify_mac_budgeted};
use super::secret::SecretBytes;

const MAX_SAFE_BAGS: usize = 32;

const OID_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1");
const OID_ENCRYPTED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.6");

const OID_KEY_BAG: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.10.1.1");
const OID_PKCS8_SHROUDED_KEY_BAG: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.10.1.2");
const OID_CERT_BAG: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.10.1.3");
const OID_CRL_BAG: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.10.1.4");
const OID_CERT_TYPE_X509: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.22.1");

#[derive(Default)]
pub(crate) struct DecodedPkcs12 {
    pub key: Option<SecretBytes>,
    pub certs: Vec<Vec<u8>>,
}

/// Decodes a PKCS#12 v3 archive in a single pass under a cumulative KDF iteration budget.
pub(crate) fn decode_pkcs12_single_pass(pfx_bytes: &[u8], password: &str) -> Result<DecodedPkcs12, CertificateError> {
    let (pfx_der, trailing) = first_element_to_der(pfx_bytes)?;
    if !trailing.is_empty() {
        return Err(CertificateError::MalformedPfx);
    }
    let (auth_safe_octets, mac_tlv) = parse_outer_pfx(pfx_der.as_slice())?;
    let mut budget = KdfBudget::default();
    verify_mac_section(
        mac_tlv.ok_or(CertificateError::MissingMac)?,
        auth_safe_octets,
        password,
        &mut budget,
    )?;
    let mut out = DecodedPkcs12::default();
    let mut bag_count = 0usize;
    decode_authenticated_safe(auth_safe_octets, password, &mut budget, &mut bag_count, &mut out)?;
    Ok(out)
}

fn parse_outer_pfx(pfx_der: &[u8]) -> Result<(&[u8], Option<&[u8]>), CertificateError> {
    let mut reader = SliceReader::new(pfx_der).map_err(|_| CertificateError::MalformedPfx)?;
    reader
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
        .map_err(into_cert_err)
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

fn decode_authenticated_safe(
    bytes: &[u8],
    password: &str,
    budget: &mut KdfBudget,
    bag_count: &mut usize,
    out: &mut DecodedPkcs12,
) -> Result<(), CertificateError> {
    let (safe_der, _) = first_element_to_der(bytes)?;
    let mut reader = SliceReader::new(safe_der.as_slice()).map_err(|_| CertificateError::MalformedPfx)?;
    reader
        .sequence(|safe| {
            while !safe.is_finished() {
                decode_safe_content_info(safe, password, budget, bag_count, out)?;
            }
            Ok(())
        })
        .map_err(into_cert_err)
}

fn decode_safe_content_info(
    reader: &mut SliceReader<'_>,
    password: &str,
    budget: &mut KdfBudget,
    bag_count: &mut usize,
    out: &mut DecodedPkcs12,
) -> Result<(), DecodeErr> {
    reader.sequence(|ci| {
        let oid: ObjectIdentifier = ci.decode()?;
        if oid != OID_DATA && oid != OID_ENCRYPTED_DATA {
            return Err(DecodeErr::Cert(CertificateError::UnsupportedPfxAlgorithm));
        }
        if ci.is_finished() {
            return Ok(());
        }
        let inner = read_explicit_tag0_any(ci)?;
        if oid == OID_ENCRYPTED_DATA {
            return decode_encrypted_safe(inner.value(), password, budget, bag_count, out);
        }
        let octets: &OctetStringRef = inner.try_into()?;
        decode_safe_contents(octets.as_bytes(), password, budget, bag_count, out)
    })
}

struct EncryptedDataFields<'a> {
    alg_oid: ObjectIdentifier,
    params_der: &'a [u8],
    ciphertext: Option<Cow<'a, [u8]>>,
}

fn decode_encrypted_safe(
    enc_data_value: &[u8],
    password: &str,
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
        decrypt_pbe_budgeted(fields.alg_oid, fields.params_der, &ct, password, budget).map_err(DecodeErr::Cert)?;
    decode_safe_contents(plain.as_slice(), password, budget, bag_count, out)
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
            Some(join_encrypted_content(eci.decode()?)?)
        };
        Ok(EncryptedDataFields {
            alg_oid,
            params_der,
            ciphertext,
        })
    })
}

/// `encryptedContent` is `[0] IMPLICIT OCTET STRING`: one string in DER, a list of segments in BER.
fn join_encrypted_content(content: AnyRef<'_>) -> Result<Cow<'_, [u8]>, DecodeErr> {
    if content.tag() == TagNumber(0).context_specific(false) {
        return Ok(Cow::Borrowed(content.value()));
    }
    if content.tag() != TagNumber(0).context_specific(true) {
        return Err(DecodeErr::Der);
    }
    let mut segments = SliceReader::new(content.value())?;
    let mut joined = Vec::with_capacity(content.value().len());
    while !segments.is_finished() {
        let segment: &OctetStringRef = segments.decode()?;
        joined.extend_from_slice(segment.as_bytes());
    }
    Ok(Cow::Owned(joined))
}

fn decode_safe_contents(
    bytes: &[u8],
    password: &str,
    budget: &mut KdfBudget,
    bag_count: &mut usize,
    out: &mut DecodedPkcs12,
) -> Result<(), DecodeErr> {
    let (contents_der, _) = first_element_to_der(bytes).map_err(DecodeErr::Cert)?;
    let mut reader = SliceReader::new(contents_der.as_slice())?;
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
            OID_KEY_BAG | OID_PKCS8_SHROUDED_KEY_BAG if out.key.is_some() => {
                return Err(DecodeErr::Cert(CertificateError::SeveralPrivateKeys));
            }
            OID_KEY_BAG => out.key = Some(SecretBytes::from_slice(val_tlv)),
            OID_PKCS8_SHROUDED_KEY_BAG => out.key = Some(decrypt_shrouded_key_bag(val_tlv, password, budget)?),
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

#[cfg(test)]
mod tests {
    use der::Encode;

    use super::*;

    /// A constructed element with an indefinite length.
    fn ber(tag: u8, items: &[&[u8]]) -> Vec<u8> {
        [&[tag, 0x80], items.concat().as_slice(), &[0, 0]].concat()
    }

    fn oid(oid: ObjectIdentifier) -> Vec<u8> {
        oid.to_der().unwrap()
    }

    /// One bag or content of every accepted kind, with a KDF of one iteration.
    fn authenticated_safe() -> Vec<u8> {
        let content_info = |kind, content: &[u8]| ber(0x30, &[&oid(kind), &ber(0xA0, &[content])]);
        let octets = |content: &[u8]| ber(0x24, &[&[0x04, content.len() as u8], content]);
        let rc2 = ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.1.6");
        let alg = ber(0x30, &[&oid(rc2), &[0x30, 0x07, 0x04, 0x02, 1, 2, 0x02, 0x01, 1]]);
        let encrypted_key = ber(0x30, &[&alg, &octets(&[7; 8])]);
        let cert = ber(
            0x30,
            &[&oid(OID_CERT_TYPE_X509), &ber(0xA0, &[&octets(b"certificate")])],
        );
        let safe = |bag: &[u8]| content_info(OID_DATA, &octets(&ber(0x30, &[bag])));
        let encrypted = ber(0x30, &[&oid(OID_DATA), &alg, &ber(0xA0, &[&octets(&[7; 8])])]);
        ber(
            0x30,
            &[
                &safe(&content_info(OID_CERT_BAG, &cert)),
                &safe(&content_info(OID_CRL_BAG, &[0x05, 0x00])),
                &safe(&content_info(OID_PKCS8_SHROUDED_KEY_BAG, &encrypted_key)),
                &content_info(OID_ENCRYPTED_DATA, &ber(0x30, &[&[0x02, 1, 0], &encrypted])),
            ],
        )
    }

    /// The whole file around `authenticated_safe`, with a MAC of one iteration that does not match.
    fn whole_file() -> Vec<u8> {
        let safe = authenticated_safe();
        let segment = |part: &[u8]| [&[0x04, part.len() as u8], part].concat();
        let octets = ber(0x24, &[&safe.chunks(100).flat_map(segment).collect::<Vec<u8>>()]);
        let sha256 = oid(ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1"));
        let digest = ber(0x30, &[&ber(0x30, &[&sha256, &[0x05, 0x00]]), &segment(&[9; 32])]);
        let mac = ber(0x30, &[&digest, &[0x04, 0x02, 1, 2, 0x02, 0x01, 1]]);
        ber(
            0x30,
            &[
                &[0x02, 1, 3],
                &ber(0x30, &[&oid(OID_DATA), &ber(0xA0, &[&octets])]),
                &mac,
            ],
        )
    }

    fn decode(safe: &[u8]) -> (Result<(), CertificateError>, DecodedPkcs12) {
        let mut out = DecodedPkcs12::default();
        let result = decode_authenticated_safe(safe, "pw", &mut KdfBudget::default(), &mut 0, &mut out);
        (result, out)
    }

    /// Calls the decoder directly: the blocking task that opens a file turns a panic into an error.
    #[test]
    fn cut_or_changed_content_never_panics() {
        let safe = authenticated_safe();
        let (result, out) = decode(&safe);
        assert_eq!(out.certs, [b"certificate"], "the sample reaches the bags");
        assert_eq!(
            result,
            Err(CertificateError::MalformedPfx),
            "the key is not real ciphertext"
        );
        for position in 0..safe.len() {
            assert!(decode(&safe[..position]).0.is_err());
            for change in [0x01, 0x04, 0x20, 0x80, 0xFF] {
                let mut changed = safe.clone();
                changed[position] ^= change;
                let _ = decode(&changed);
            }
        }
    }

    #[test]
    fn a_cut_or_changed_file_never_panics() {
        let file = whole_file();
        let open = |file: &[u8]| decode_pkcs12_single_pass(file, "pw").err();
        assert_eq!(
            open(&file),
            Some(CertificateError::WrongPassword),
            "the sample reaches the MAC"
        );
        for position in 0..file.len() {
            assert!(open(&file[..position]).is_some());
            for change in [0x01, 0x04, 0x20, 0x80, 0xFF] {
                let mut changed = file.clone();
                changed[position] ^= change;
                let _ = open(&changed);
            }
        }
    }
}
