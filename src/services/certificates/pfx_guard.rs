//! Pre-KDF ASN.1 DER inspection for PKCS#12 archives (#439, #436).
//!
//! Reads the unencrypted outer `PFX`, `MacData`, `AuthenticatedSafe` `EncryptedData` headers, and
//! any unencrypted `SafeContents` `pkcs8ShroudedKeyBag` headers BEFORE deriving any key. Refuses
//! `scrypt`, disallowed PBE algorithms outside ICP-Brasil exports (PBES2+PBKDF2 and legacy PKCS#12
//! PBE), and excessive per-derivation or cumulative iteration counts.
//!
//! Limitation (documented in ADR 0086): a `pkcs8ShroudedKeyBag` nested inside an `EncryptedData`
//! safe bag cannot be inspected before the outer safe bag is decrypted; those inner bags remain
//! bounded by `p12-keystore`'s per-derivation limits, the 64 KiB file cap, and the 1-at-a-time
//! `open_async` semaphore.

use const_oid::ObjectIdentifier;
use der::asn1::{OctetStringRef, UintRef};
use der::{Reader, SliceReader, Tag, TagMode, TagNumber};

use super::error::CertificateError;

/// Maximum iterations allowed for any single readable KDF/MAC derivation.
pub const MAX_KDF_ITERATIONS: u64 = 300_000;
/// Maximum cumulative iterations across all readable derivations in one PFX archive.
pub const MAX_TOTAL_KDF_ITERATIONS: u64 = 600_000;

const OID_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1");
const OID_ENCRYPTED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.6");
const OID_PBES2: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.5.13");
const OID_PBKDF2: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.5.12");
const OID_PKCS8_SHROUDED_KEY_BAG: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.10.1.2");

const ALLOWED_PKCS12_PBE: &[ObjectIdentifier] = &[
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.1.1"),
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.1.2"),
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.1.3"),
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.1.4"),
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.1.5"),
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.1.6"),
];

/// Validates readable PFX KDF algorithms and iteration budgets before running any derivation.
pub(crate) fn validate_before_kdf(pfx_bytes: &[u8]) -> Result<(), CertificateError> {
    let mut reader = SliceReader::new(pfx_bytes).map_err(|_| CertificateError::MalformedPfx)?;
    let mut total_iters: u64 = 0;
    reader
        .sequence(|seq| {
            let _version: UintRef<'_> = seq.decode()?;
            let auth_safe_octets = read_data_content_info(seq)?;
            if !seq.is_finished() {
                check_mac_data(seq, &mut total_iters)?;
            }
            inspect_authenticated_safe(auth_safe_octets, &mut total_iters)?;
            Ok(())
        })
        .map_err(map_der_or_cert_err)?;
    Ok(())
}

fn read_data_content_info<'a>(reader: &mut SliceReader<'a>) -> Result<&'a [u8], GuardErr> {
    reader.sequence(|ci| {
        let oid: ObjectIdentifier = ci.decode()?;
        if oid != OID_DATA {
            return Err(GuardErr::Malformed);
        }
        let octets: OctetStringRef<'a> = ci
            .context_specific::<OctetStringRef<'a>>(TagNumber::N0, TagMode::Explicit)?
            .ok_or(GuardErr::Malformed)?;
        Ok(octets.as_bytes())
    })
}

fn check_mac_data(reader: &mut SliceReader<'_>, total_iters: &mut u64) -> Result<(), GuardErr> {
    reader.sequence(|mac| {
        let _digest_info = mac.tlv_bytes()?;
        let _salt: OctetStringRef<'_> = mac.decode()?;
        let iters = if mac.is_finished() { 1 } else { decode_u64(mac)? };
        add_iterations(iters, total_iters)
    })
}

fn inspect_authenticated_safe(bytes: &[u8], total_iters: &mut u64) -> Result<(), GuardErr> {
    let mut reader = SliceReader::new(bytes)?;
    reader.sequence(|safe| {
        while !safe.is_finished() {
            inspect_safe_content_info(safe, total_iters)?;
        }
        Ok(())
    })
}

fn inspect_safe_content_info(reader: &mut SliceReader<'_>, total_iters: &mut u64) -> Result<(), GuardErr> {
    reader.sequence(|ci| {
        let oid: ObjectIdentifier = ci.decode()?;
        if ci.is_finished() {
            return Ok(());
        }
        let inner = ci
            .context_specific::<der::AnyRef<'_>>(TagNumber::N0, TagMode::Explicit)?
            .ok_or(GuardErr::Malformed)?;
        if oid == OID_ENCRYPTED_DATA {
            inspect_encrypted_data(inner.value(), total_iters)?;
        } else if oid == OID_DATA {
            let octets = OctetStringRef::try_from(inner)?;
            inspect_safe_contents(octets.as_bytes(), total_iters)?;
        }
        Ok(())
    })
}

fn inspect_encrypted_data(bytes: &[u8], total_iters: &mut u64) -> Result<(), GuardErr> {
    let mut reader = SliceReader::new(bytes)?;
    let _version: UintRef<'_> = reader.decode()?;
    reader.sequence(|eci| {
        let _content_type: ObjectIdentifier = eci.decode()?;
        check_pbe_algorithm_id(eci, total_iters)?;
        while !eci.is_finished() {
            let _ = eci.tlv_bytes()?;
        }
        Ok(())
    })
}

fn inspect_safe_contents(bytes: &[u8], total_iters: &mut u64) -> Result<(), GuardErr> {
    let mut reader = SliceReader::new(bytes)?;
    reader.sequence(|bags| {
        while !bags.is_finished() {
            inspect_safe_bag(bags, total_iters)?;
        }
        Ok(())
    })
}

fn inspect_safe_bag(reader: &mut SliceReader<'_>, total_iters: &mut u64) -> Result<(), GuardErr> {
    reader.sequence(|bag| {
        let bag_id: ObjectIdentifier = bag.decode()?;
        let val = bag
            .context_specific::<der::AnyRef<'_>>(TagNumber::N0, TagMode::Explicit)?
            .ok_or(GuardErr::Malformed)?;
        if bag_id == OID_PKCS8_SHROUDED_KEY_BAG {
            let mut epki = SliceReader::new(val.value())?;
            check_pbe_algorithm_id(&mut epki, total_iters)?;
            while !epki.is_finished() {
                let _ = epki.tlv_bytes()?;
            }
        }
        while !bag.is_finished() {
            let _ = bag.tlv_bytes()?;
        }
        Ok(())
    })
}

fn check_pbe_algorithm_id(reader: &mut SliceReader<'_>, total_iters: &mut u64) -> Result<(), GuardErr> {
    reader.sequence(|alg| {
        let oid: ObjectIdentifier = alg.decode()?;
        if oid == OID_PBES2 {
            check_pbes2_params(alg, total_iters)
        } else if ALLOWED_PKCS12_PBE.contains(&oid) {
            check_pkcs12_pbe_params(alg, total_iters)
        } else {
            Err(GuardErr::UnsupportedAlg)
        }
    })
}

fn check_pbes2_params(reader: &mut SliceReader<'_>, total_iters: &mut u64) -> Result<(), GuardErr> {
    reader.sequence(|pbes2| {
        check_pbes2_kdf(pbes2, total_iters)?;
        let _enc_scheme = pbes2.tlv_bytes()?;
        Ok(())
    })
}

fn check_pbes2_kdf(reader: &mut SliceReader<'_>, total_iters: &mut u64) -> Result<(), GuardErr> {
    reader.sequence(|kdf| {
        let kdf_oid: ObjectIdentifier = kdf.decode()?;
        if kdf_oid != OID_PBKDF2 {
            return Err(GuardErr::UnsupportedAlg);
        }
        check_pbkdf2_params(kdf, total_iters)
    })
}

fn check_pbkdf2_params(reader: &mut SliceReader<'_>, total_iters: &mut u64) -> Result<(), GuardErr> {
    reader.sequence(|pbkdf2| {
        let _salt = pbkdf2.tlv_bytes()?;
        let iters = decode_u64(pbkdf2)?;
        add_iterations(iters, total_iters)?;
        while !pbkdf2.is_finished() {
            let _ = pbkdf2.tlv_bytes()?;
        }
        Ok(())
    })
}

fn check_pkcs12_pbe_params(reader: &mut SliceReader<'_>, total_iters: &mut u64) -> Result<(), GuardErr> {
    reader.sequence(|params| {
        let _salt: OctetStringRef<'_> = params.decode()?;
        let iters = decode_u64(params)?;
        add_iterations(iters, total_iters)
    })
}

fn add_iterations(iters: u64, total: &mut u64) -> Result<(), GuardErr> {
    if iters == 0 || iters > MAX_KDF_ITERATIONS {
        return Err(GuardErr::ExcessiveKdf);
    }
    *total = total.saturating_add(iters);
    if *total > MAX_TOTAL_KDF_ITERATIONS {
        return Err(GuardErr::ExcessiveKdf);
    }
    Ok(())
}

fn decode_u64(reader: &mut SliceReader<'_>) -> Result<u64, GuardErr> {
    let uint: UintRef<'_> = reader.decode()?;
    let bytes = uint.as_bytes();
    if bytes.len() > 8 {
        return Err(GuardErr::ExcessiveKdf);
    }
    let mut val = 0u64;
    for &b in bytes {
        val = (val << 8) | u64::from(b);
    }
    Ok(val)
}

enum GuardErr {
    Malformed,
    UnsupportedAlg,
    ExcessiveKdf,
    Der(der::Error),
}

impl From<der::Error> for GuardErr {
    fn from(err: der::Error) -> Self {
        Self::Der(err)
    }
}

impl der::FixedTag for GuardErr {
    const TAG: Tag = Tag::Sequence;
}

fn map_der_or_cert_err(err: GuardErr) -> CertificateError {
    match err {
        GuardErr::UnsupportedAlg => CertificateError::UnsupportedPfxAlgorithm,
        GuardErr::ExcessiveKdf => CertificateError::ExcessiveKdfWork,
        GuardErr::Malformed | GuardErr::Der(_) => CertificateError::MalformedPfx,
    }
}
