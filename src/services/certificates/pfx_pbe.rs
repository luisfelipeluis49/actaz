//! Budgeted PKCS#12 MAC verification and PBES2/PBES1 decryption (#439, #436).
//!
//! Enforces a single cumulative iteration budget across every KDF invocation in a `.pfx`/`.p12`
//! archive and refuses `scrypt` and any cipher/KDF outside ICP-Brasil A1 exports.

use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockCipherDecrypt, BlockModeDecrypt, KeyInit, KeyIvInit};
use const_oid::ObjectIdentifier;
use der::asn1::{OctetStringRef, UintRef};
use der::{Decode, Reader, SliceReader};
use des::TdesEde3;
use hmac::{Hmac, Mac};
use pkcs5::pbes2;
use pkcs12::kdf::{self, Pkcs12KeyType};
use rc2::Rc2;
use sha1::Sha1;
use sha2::{Sha224, Sha256, Sha384, Sha512, Sha512_224, Sha512_256};

use super::error::CertificateError;
use super::secret::SecretBytes;

/// Maximum iterations allowed for any single KDF/MAC derivation.
pub const MAX_KDF_ITERATIONS: u64 = 300_000;
/// Maximum cumulative iterations across all derivations in one PFX archive.
pub const MAX_TOTAL_KDF_ITERATIONS: u64 = 600_000;

const OID_PBES2: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.5.13");
const OID_PBKDF2: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.5.12");
const OID_PBE_SHA1_3DES_CBC: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.1.3");
const OID_PBE_SHA1_128BIT_RC2_CBC: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.1.5");
const OID_PBE_SHA1_40BIT_RC2_CBC: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.1.6");

const OID_SHA1: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.14.3.2.26");
const OID_SHA224: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.4");
const OID_SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");
const OID_SHA384: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.2");
const OID_SHA512: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.3");
const OID_SHA512_224: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.5");
const OID_SHA512_256: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.6");

#[derive(Default)]
pub(crate) struct KdfBudget {
    total: u64,
}

impl KdfBudget {
    pub(crate) fn charge(&mut self, iterations: u64) -> Result<i32, CertificateError> {
        if iterations == 0 || iterations > MAX_KDF_ITERATIONS {
            return Err(CertificateError::ExcessiveKdfWork);
        }
        self.total = self.total.saturating_add(iterations);
        if self.total > MAX_TOTAL_KDF_ITERATIONS {
            return Err(CertificateError::ExcessiveKdfWork);
        }
        i32::try_from(iterations).map_err(|_| CertificateError::ExcessiveKdfWork)
    }
}

/// Verifies a PKCS#12 `MacData` HMAC using an allowlisted digest within `budget`.
pub(crate) fn verify_mac_budgeted(
    digest_oid: ObjectIdentifier,
    salt: &[u8],
    expected_digest: &[u8],
    iterations: u64,
    data: &[u8],
    password: &str,
    budget: &mut KdfBudget,
) -> Result<(), CertificateError> {
    if !is_supported_mac_digest(digest_oid) {
        return Err(CertificateError::UnsupportedPfxAlgorithm);
    }
    let rounds = budget.charge(iterations)?;
    match digest_oid {
        OID_SHA1 => verify_hmac::<Sha1>(salt, expected_digest, rounds, data, password),
        OID_SHA224 => verify_hmac::<Sha224>(salt, expected_digest, rounds, data, password),
        OID_SHA256 => verify_hmac::<Sha256>(salt, expected_digest, rounds, data, password),
        OID_SHA384 => verify_hmac::<Sha384>(salt, expected_digest, rounds, data, password),
        OID_SHA512 => verify_hmac::<Sha512>(salt, expected_digest, rounds, data, password),
        OID_SHA512_224 => verify_hmac::<Sha512_224>(salt, expected_digest, rounds, data, password),
        OID_SHA512_256 => verify_hmac::<Sha512_256>(salt, expected_digest, rounds, data, password),
        _ => Err(CertificateError::UnsupportedPfxAlgorithm),
    }
}

fn is_supported_mac_digest(oid: ObjectIdentifier) -> bool {
    matches!(
        oid,
        OID_SHA1 | OID_SHA224 | OID_SHA256 | OID_SHA384 | OID_SHA512 | OID_SHA512_224 | OID_SHA512_256
    )
}

fn verify_hmac<D>(
    salt: &[u8],
    expected: &[u8],
    rounds: i32,
    data: &[u8],
    password: &str,
) -> Result<(), CertificateError>
where
    D: hmac::digest::Digest + hmac::digest::FixedOutputReset + hmac::digest::block_api::BlockSizeUser + hmac::EagerHash,
{
    let key = SecretBytes::new(
        kdf::derive_key_utf8::<D>(
            password,
            salt,
            Pkcs12KeyType::Mac,
            rounds,
            <D as hmac::digest::Digest>::output_size(),
        )
        .map_err(|_| CertificateError::MalformedPfx)?,
    );
    let mut mac = Hmac::<D>::new_from_slice(key.as_slice()).map_err(|_| CertificateError::MalformedPfx)?;
    mac.update(data);
    mac.verify_slice(expected).map_err(|_| CertificateError::WrongPassword)
}

/// Validates an encryption algorithm header (including PBES2 KDF allowlist) even when ciphertext is absent.
pub(crate) fn validate_pbe_algorithm_only(
    alg_oid: ObjectIdentifier,
    params_der: &[u8],
) -> Result<(), CertificateError> {
    if alg_oid == OID_PBES2 {
        ensure_pbes2_uses_pbkdf2(params_der)?;
        return Ok(());
    }
    if matches!(
        alg_oid,
        OID_PBE_SHA1_3DES_CBC | OID_PBE_SHA1_128BIT_RC2_CBC | OID_PBE_SHA1_40BIT_RC2_CBC
    ) {
        return Ok(());
    }
    Err(CertificateError::UnsupportedPfxAlgorithm)
}

fn ensure_pbes2_uses_pbkdf2(params_der: &[u8]) -> Result<(), CertificateError> {
    let mut reader = SliceReader::new(params_der).map_err(|_| CertificateError::MalformedPfx)?;
    let kdf_oid = reader
        .sequence(|pbes2| {
            let oid = pbes2.sequence(|kdf| {
                let oid: ObjectIdentifier = kdf.decode()?;
                while !kdf.is_finished() {
                    let _ = kdf.tlv_bytes()?;
                }
                Ok::<_, der::Error>(oid)
            })?;
            let _enc = pbes2.tlv_bytes()?;
            Ok(oid)
        })
        .map_err(|_: der::Error| CertificateError::MalformedPfx)?;
    if kdf_oid != OID_PBKDF2 {
        return Err(CertificateError::UnsupportedPfxAlgorithm);
    }
    Ok(())
}

/// Decrypts an `EncryptedData` or `EncryptedPrivateKeyInfo` payload strictly inside `budget`.
pub(crate) fn decrypt_pbe_budgeted(
    alg_oid: ObjectIdentifier,
    params_der: &[u8],
    ciphertext: &[u8],
    password: &str,
    budget: &mut KdfBudget,
) -> Result<SecretBytes, CertificateError> {
    if alg_oid == OID_PBES2 {
        return decrypt_pbes2(params_der, ciphertext, password, budget);
    }
    match alg_oid {
        OID_PBE_SHA1_3DES_CBC => decrypt_pbes1::<TdesEde3>(params_der, ciphertext, password, 24, budget),
        OID_PBE_SHA1_128BIT_RC2_CBC => decrypt_pbes1::<Rc2>(params_der, ciphertext, password, 16, budget),
        OID_PBE_SHA1_40BIT_RC2_CBC => decrypt_pbes1::<Rc2>(params_der, ciphertext, password, 5, budget),
        _ => Err(CertificateError::UnsupportedPfxAlgorithm),
    }
}

fn decrypt_pbes2(
    params_der: &[u8],
    ciphertext: &[u8],
    password: &str,
    budget: &mut KdfBudget,
) -> Result<SecretBytes, CertificateError> {
    ensure_pbes2_uses_pbkdf2(params_der)?;
    let params = pbes2::Parameters::from_der(params_der).map_err(|_| CertificateError::MalformedPfx)?;
    let pbes2::Kdf::Pbkdf2(pbkdf2) = &params.kdf else {
        return Err(CertificateError::UnsupportedPfxAlgorithm);
    };
    let _ = budget.charge(u64::from(pbkdf2.iteration_count))?;
    let plain = params
        .decrypt(password.as_bytes(), ciphertext)
        .map_err(|_| CertificateError::WrongPassword)?;
    Ok(SecretBytes::new(plain))
}

fn decrypt_pbes1<C>(
    params_der: &[u8],
    ciphertext: &[u8],
    password: &str,
    key_len: usize,
    budget: &mut KdfBudget,
) -> Result<SecretBytes, CertificateError>
where
    C: KeyInit + BlockCipherDecrypt,
{
    let (salt, iterations) = parse_pkcs12_pbe_params(params_der)?;
    // PKCS#12 PBES1 invokes the KDF twice (encryption key + IV); charge both honestly.
    let rounds = budget.charge(iterations)?;
    let _ = budget.charge(iterations)?;
    let key = SecretBytes::new(
        kdf::derive_key_utf8::<Sha1>(password, salt, Pkcs12KeyType::EncryptionKey, rounds, key_len)
            .map_err(|_| CertificateError::MalformedPfx)?,
    );
    let iv = SecretBytes::new(
        kdf::derive_key_utf8::<Sha1>(password, salt, Pkcs12KeyType::Iv, rounds, 8)
            .map_err(|_| CertificateError::MalformedPfx)?,
    );
    let cipher = cbc::Decryptor::<C>::new_from_slices(key.as_slice(), iv.as_slice())
        .map_err(|_| CertificateError::MalformedPfx)?;
    let plain = cipher
        .decrypt_padded_vec::<Pkcs7>(ciphertext)
        .map_err(|_| CertificateError::WrongPassword)?;
    Ok(SecretBytes::new(plain))
}

fn parse_pkcs12_pbe_params(params_der: &[u8]) -> Result<(&[u8], u64), CertificateError> {
    let mut reader = SliceReader::new(params_der).map_err(|_| CertificateError::MalformedPfx)?;
    reader
        .sequence(|seq| {
            let salt: &OctetStringRef = seq.decode()?;
            let iters = decode_u64_der(seq)?;
            Ok((salt.as_bytes(), iters))
        })
        .map_err(|_: der::Error| CertificateError::MalformedPfx)
}

pub(crate) fn decode_u64_der(reader: &mut SliceReader<'_>) -> Result<u64, der::Error> {
    let uint: UintRef<'_> = reader.decode()?;
    let bytes = uint.as_bytes();
    if bytes.len() > 8 {
        return Ok(u64::MAX);
    }
    let mut val = 0u64;
    for &b in bytes {
        val = (val << 8) | u64::from(b);
    }
    Ok(val)
}
