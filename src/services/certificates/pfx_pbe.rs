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

/// Maximum iteration count that one key derivation (MAC, `EncryptedData` or key bag) may ask for.
pub const MAX_KDF_ITERATIONS: u64 = 300_000;
/// Maximum iterations run for one PFX archive, counting every pass of every derivation.
pub const MAX_TOTAL_KDF_ITERATIONS: u64 = 600_000;

const SHA1_LEN: usize = 20;
const PBES1_IV_LEN: usize = 8;

const OID_PBES2: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.5.13");
const OID_PBKDF2: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.5.12");
const OID_DES_EDE3_CBC: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.3.7");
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
    /// Charges a derivation before it runs. The KDFs repeat all iterations for each hash output that the
    /// derived bytes need, so `passes` is the sum of `ceil(derived length / hash length)`.
    fn charge(&mut self, iterations: u64, passes: usize) -> Result<i32, CertificateError> {
        if iterations == 0 || iterations > MAX_KDF_ITERATIONS {
            return Err(CertificateError::ExcessiveKdfWork);
        }
        self.total = self.total.saturating_add(iterations.saturating_mul(passes as u64));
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
    // The MAC key has the length of the digest: one pass.
    let rounds = budget.charge(iterations, 1)?;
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
    let key_len = <D as hmac::digest::Digest>::output_size();
    let key = derive_pkcs12_key::<D>(password, salt, Pkcs12KeyType::Mac, rounds, key_len)?;
    let mut mac = Hmac::<D>::new_from_slice(key.as_slice()).map_err(|_| CertificateError::MalformedPfx)?;
    mac.update(data);
    mac.verify_slice(expected).map_err(|_| CertificateError::WrongPassword)
}

/// Runs the PKCS#12 KDF on the password as UTF-16 with a final NUL. Characters outside the Basic Multilingual
/// Plane take two units, as OpenSSL writes them.
fn derive_pkcs12_key<D>(
    password: &str,
    salt: &[u8],
    purpose: Pkcs12KeyType,
    rounds: i32,
    key_len: usize,
) -> Result<SecretBytes, CertificateError>
where
    D: hmac::digest::Digest + hmac::digest::FixedOutputReset + hmac::digest::block_api::BlockSizeUser,
{
    let mut utf16 = SecretBytes::with_capacity(password.len() * 2 + 2);
    for unit in password.encode_utf16() {
        utf16.extend_from_slice(&unit.to_be_bytes());
    }
    utf16.extend_from_slice(&[0, 0]);
    kdf::derive_key::<D>(utf16.as_slice(), salt, purpose, rounds, key_len)
        .map(SecretBytes::new)
        .map_err(|_| CertificateError::MalformedPfx)
}

/// Validates an encryption algorithm header (including the PBES2 allowlists) even when ciphertext is absent.
pub(crate) fn validate_pbe_algorithm_only(
    alg_oid: ObjectIdentifier,
    params_der: &[u8],
) -> Result<(), CertificateError> {
    if alg_oid == OID_PBES2 {
        return ensure_pbes2_is_supported(params_der);
    }
    if matches!(
        alg_oid,
        OID_PBE_SHA1_3DES_CBC | OID_PBE_SHA1_128BIT_RC2_CBC | OID_PBE_SHA1_40BIT_RC2_CBC
    ) {
        return Ok(());
    }
    Err(CertificateError::UnsupportedPfxAlgorithm)
}

/// Checks the KDF and the cipher by OID, before the `pkcs5` parser reports an unknown one as damaged data.
fn ensure_pbes2_is_supported(params_der: &[u8]) -> Result<(), CertificateError> {
    let mut reader = SliceReader::new(params_der).map_err(|_| CertificateError::MalformedPfx)?;
    let (kdf_oid, cipher_oid) = reader
        .sequence(|pbes2| Ok((parse_alg_oid_only(pbes2)?, parse_alg_oid_only(pbes2)?)))
        .map_err(|_: der::Error| CertificateError::MalformedPfx)?;
    if kdf_oid != OID_PBKDF2 {
        return Err(CertificateError::UnsupportedPfxAlgorithm);
    }
    match cipher_oid {
        pbes2::AES_128_CBC_OID
        | pbes2::AES_192_CBC_OID
        | pbes2::AES_256_CBC_OID
        | pbes2::AES_128_GCM_OID
        | pbes2::AES_256_GCM_OID => Ok(()),
        OID_DES_EDE3_CBC => Err(CertificateError::Pbes2TripleDes),
        _ => Err(CertificateError::UnsupportedPfxAlgorithm),
    }
}

/// Reads an `AlgorithmIdentifier` and returns its OID without looking at the parameters.
pub(crate) fn parse_alg_oid_only(reader: &mut SliceReader<'_>) -> Result<ObjectIdentifier, der::Error> {
    reader.sequence(|alg| {
        let oid: ObjectIdentifier = alg.decode()?;
        while !alg.is_finished() {
            let _ = alg.tlv_bytes()?;
        }
        Ok(oid)
    })
}

/// Decrypts an `EncryptedData` or `EncryptedPrivateKeyInfo` payload strictly inside `budget`.
///
/// The MAC already proved the password, so a payload that does not decrypt is a damaged file.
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
    ensure_pbes2_is_supported(params_der)?;
    let params = pbes2::Parameters::from_der(params_der).map_err(|_| CertificateError::MalformedPfx)?;
    let pbes2::Kdf::Pbkdf2(pbkdf2) = &params.kdf else {
        return Err(CertificateError::UnsupportedPfxAlgorithm);
    };
    let passes = params.encryption.key_size().div_ceil(prf_output_len(pbkdf2.prf)?);
    let _ = budget.charge(u64::from(pbkdf2.iteration_count), passes)?;
    let plain = params
        .decrypt(password.as_bytes(), ciphertext)
        .map_err(|_| CertificateError::MalformedPfx)?;
    Ok(SecretBytes::new(plain))
}

fn prf_output_len(prf: pbes2::Pbkdf2Prf) -> Result<usize, CertificateError> {
    match prf {
        pbes2::Pbkdf2Prf::HmacWithSha1 => Ok(SHA1_LEN),
        pbes2::Pbkdf2Prf::HmacWithSha224 => Ok(28),
        pbes2::Pbkdf2Prf::HmacWithSha256 => Ok(32),
        pbes2::Pbkdf2Prf::HmacWithSha384 => Ok(48),
        pbes2::Pbkdf2Prf::HmacWithSha512 => Ok(64),
        _ => Err(CertificateError::UnsupportedPfxAlgorithm),
    }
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
    let rounds = budget.charge(iterations, pbes1_passes(key_len))?;
    let key = derive_pkcs12_key::<Sha1>(password, salt, Pkcs12KeyType::EncryptionKey, rounds, key_len)?;
    let iv = derive_pkcs12_key::<Sha1>(password, salt, Pkcs12KeyType::Iv, rounds, PBES1_IV_LEN)?;
    let cipher = cbc::Decryptor::<C>::new_from_slices(key.as_slice(), iv.as_slice())
        .map_err(|_| CertificateError::MalformedPfx)?;
    let plain = cipher
        .decrypt_padded_vec::<Pkcs7>(ciphertext)
        .map_err(|_| CertificateError::MalformedPfx)?;
    Ok(SecretBytes::new(plain))
}

/// Three passes for 3DES (a 24-byte key takes two SHA-1 outputs, the IV one) and two for RC2.
fn pbes1_passes(key_len: usize) -> usize {
    key_len.div_ceil(SHA1_LEN) + PBES1_IV_LEN.div_ceil(SHA1_LEN)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// No PBES1 file can exceed the limit per derivation alone: PBES1 takes at least two passes, and two passes of
    /// 300,001 iterations also exceed the total. The untouched total shows which limit refused the charge.
    #[test]
    fn pbes1_over_the_iteration_limit_is_refused_by_that_limit_and_not_by_the_total() {
        for key_len in [5, 16, 24] {
            let mut budget = KdfBudget::default();
            assert_eq!(
                budget.charge(MAX_KDF_ITERATIONS + 1, pbes1_passes(key_len)),
                Err(CertificateError::ExcessiveKdfWork)
            );
            assert_eq!(budget.total, 0);
        }
    }

    #[test]
    fn pbes1_charges_three_passes_for_3des_and_two_for_rc2() {
        assert_eq!([24, 16, 5].map(pbes1_passes), [3, 2, 2]);
    }

    #[test]
    fn the_total_limit_is_inclusive_and_covers_every_charge() {
        let mut budget = KdfBudget::default();
        assert_eq!(budget.charge(MAX_KDF_ITERATIONS, 1), Ok(300_000));
        assert_eq!(budget.charge(100_000, 3), Ok(100_000));
        assert_eq!(budget.total, MAX_TOTAL_KDF_ITERATIONS);
        assert_eq!(budget.charge(1, 1), Err(CertificateError::ExcessiveKdfWork));
        assert_eq!(
            KdfBudget::default().charge(0, 1),
            Err(CertificateError::ExcessiveKdfWork)
        );
    }
}
