//! Crafted PKCS#12 adversarial and 3-cert chain test fixtures for `tests/certificates/pfx.rs` (#439).

use app::services::certificates::OID_ICP_BRASIL_CNPJ;
use const_oid::ObjectIdentifier;
use der::Encode;
use der::asn1::Utf8StringRef;
use hmac::{Hmac, KeyInit as HmacKeyInit, Mac};
use p12_keystore::{Certificate as P12Cert, KeyStore, KeyStoreEntry, PrivateKey, PrivateKeyChain};
use pkcs5::pbes2;
use pkcs8::{EncodePrivateKey, LineEnding};
use pkcs12::kdf::{self, Pkcs12KeyType};
use rcgen::{
    BasicConstraints, CertificateParams, CustomExtension, DnType, IsCa, Issuer, KeyPair, KeyUsagePurpose, date_time_ymd,
};
use rsa::PrivateKey as RsaPrivateKey;
use sha2::Sha256;

pub(super) const OID_DATA: &str = "1.2.840.113549.1.7.1";
pub(super) const OID_ENCRYPTED_DATA: &str = "1.2.840.113549.1.7.6";
const OID_PBES2: &str = "1.2.840.113549.1.5.13";
const OID_PBKDF2: &str = "1.2.840.113549.1.5.12";
const OID_HMAC_SHA1: &str = "1.2.840.113549.2.7";
const OID_HMAC_SHA256: &str = "1.2.840.113549.2.9";
const OID_AES_256_CBC: &str = "2.16.840.1.101.3.4.1.42";
const OID_DES_EDE3_CBC: &str = "1.2.840.113549.3.7";
const OID_SCRYPT: &str = "1.3.6.1.4.1.11591.4.11";
const OID_PBE_3DES: &str = "1.2.840.113549.1.12.1.3";
const OID_PBE_RC2_40: &str = "1.2.840.113549.1.12.1.6";
const OID_KEY_BAG: &str = "1.2.840.113549.1.12.10.1.1";
const OID_CERT_BAG: &str = "1.2.840.113549.1.12.10.1.3";
const OID_X509_CERT: &str = "1.2.840.113549.1.9.22.1";
const OID_SHROUDED_KEY_BAG: &str = "1.2.840.113549.1.12.10.1.2";
const OID_SECRET_BAG: &str = "1.2.840.113549.1.12.10.1.5";
const OID_SHA256: &str = "2.16.840.1.101.3.4.2.1";

/// PBES2 with a cipher that `pkcs5` can write, so the content can really be decrypted.
pub(super) fn pbes2_encrypt(password: &str, iterations: u32, plaintext: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let params = pbes2::Parameters::generate_pbkdf2_sha256_aes256cbc(iterations, &[0x55; 16], [0x66; 16]).unwrap();
    let ciphertext = params.encrypt(password.as_bytes(), plaintext).unwrap();
    (der_seq(&[oid_der(OID_PBES2), params.to_der().unwrap()]), ciphertext)
}

fn pbes2_alg(prf: &str, iterations: u64, cipher: &str, iv_len: usize) -> Vec<u8> {
    let prf_alg = der_seq(&[oid_der(prf), vec![0x05, 0x00]]);
    let kdf_params = der_seq(&[der_wrap(0x04, &[0x11; 16]), iterations.to_der().unwrap(), prf_alg]);
    let kdf = der_seq(&[oid_der(OID_PBKDF2), kdf_params]);
    let encryption = der_seq(&[oid_der(cipher), der_wrap(0x04, &vec![0x22; iv_len])]);
    der_seq(&[oid_der(OID_PBES2), der_seq(&[kdf, encryption])])
}

pub(super) fn pbkdf2_sha1_aes256_alg(iterations: u64) -> Vec<u8> {
    pbes2_alg(OID_HMAC_SHA1, iterations, OID_AES_256_CBC, 16)
}

pub(super) fn pbkdf2_sha256_aes256_alg(iterations: u64) -> Vec<u8> {
    pbes2_alg(OID_HMAC_SHA256, iterations, OID_AES_256_CBC, 16)
}

fn pbes1_alg(oid: &str, iterations: u64) -> Vec<u8> {
    let params = der_seq(&[der_wrap(0x04, b"12345678"), iterations.to_der().unwrap()]);
    der_seq(&[oid_der(oid), params])
}

pub(super) fn pbe_3des_alg(iterations: u64) -> Vec<u8> {
    pbes1_alg(OID_PBE_3DES, iterations)
}

pub(super) fn pbe_rc2_40_alg(iterations: u64) -> Vec<u8> {
    pbes1_alg(OID_PBE_RC2_40, iterations)
}

/// One `EncryptedData` with content that no password decrypts.
pub(super) fn pfx_with_encrypted_data(alg: &[u8], password: &str) -> Vec<u8> {
    pfx_of(&[encrypted_data_ci(alg, &[0u8; 16])], password)
}

pub(super) fn pfx_with_scrypt_kdf(password: &str) -> Vec<u8> {
    let kdf = der_seq(&[oid_der(OID_SCRYPT), der_seq(&[])]);
    let params = der_seq(&[kdf, der_seq(&[oid_der(OID_AES_256_CBC)])]);
    pfx_with_encrypted_data(&der_seq(&[oid_der(OID_PBES2), params]), password)
}

/// PBES2 with 3DES, as `openssl pkcs12 -export -certpbe DES-EDE3-CBC` writes it.
pub(crate) fn pfx_with_pbes2_3des(password: &str) -> Vec<u8> {
    let alg = pbes2_alg(OID_HMAC_SHA256, 2048, OID_DES_EDE3_CBC, 8);
    pfx_with_encrypted_data(&alg, password)
}

/// The MAC takes 250,000 iterations and 3DES 3 x 120,000: 610,000 in all, with each count under 300,000.
pub(super) fn pfx_exceeding_cumulative_budget(password: &str) -> Vec<u8> {
    let auth_safe = der_seq(&[encrypted_data_ci(&pbe_3des_alg(120_000), &[0u8; 16])]);
    let mac = build_sha256_mac(&auth_safe, password, 250_000);
    wrap_pfx_raw_safe(&auth_safe, Some(mac))
}

pub(super) fn pfx_with_top_level_secret_bag(password: &str) -> Vec<u8> {
    pfx_of(&[data_ci(&[build_secret_bag()])], password)
}

/// An encrypted private key inside an `EncryptedData` that really decrypts. The key itself does not.
pub(super) fn pfx_with_nested_key(password: &str, mac_iters: i32, outer_iters: u32, key_alg: &[u8]) -> Vec<u8> {
    let bags = der_seq(&[shrouded_key_bag(key_alg, &[0u8; 16])]);
    let (alg, ciphertext) = pbes2_encrypt(password, outer_iters, &bags);
    let auth_safe = der_seq(&[encrypted_data_ci(&alg, &ciphertext)]);
    let mac = build_sha256_mac(&auth_safe, password, mac_iters);
    wrap_pfx_raw_safe(&auth_safe, Some(mac))
}

pub(super) fn pfx_with_secret_bag_inside_encrypted_data(password: &str) -> Vec<u8> {
    let (alg, ciphertext) = pbes2_encrypt(password, 1, &der_seq(&[build_secret_bag()]));
    pfx_of(&[encrypted_data_ci(&alg, &ciphertext)], password)
}

pub(super) struct ScrambledChainFixture {
    pub pfx_bytes: Vec<u8>,
    pub intermediate_der: Vec<u8>,
    pub root_der: Vec<u8>,
    pub unrelated_der: Vec<u8>,
}

/// Builds Root -> Intermediate -> Leaf plus an Unrelated CA, packed in scrambled order.
pub(super) fn scrambled_3_cert_chain_pfx(cnpj: &str, password: &str) -> ScrambledChainFixture {
    let mut rng = p12_keystore::rand::rng();
    let (root_key, inter_key, unrelated_key) = (
        KeyPair::generate().unwrap(),
        KeyPair::generate().unwrap(),
        KeyPair::generate().unwrap(),
    );
    let leaf_rsa = RsaPrivateKey::new(&mut rng, 2048).unwrap();
    let leaf_key = KeyPair::from_pem(&leaf_rsa.to_pkcs8_pem(LineEnding::LF).unwrap()).unwrap();
    let leaf_key_der = leaf_rsa.to_pkcs8_der().unwrap().as_bytes().to_vec();

    let root_p = ca_params("AC RAIZ ICP-BRASIL TESTE");
    let root_cert = root_p.self_signed(&root_key).unwrap();
    let inter_p = ca_params("AC INTERMEDIARIA TESTE");
    let inter_cert = inter_p.signed_by(&inter_key, &Issuer::new(root_p, root_key)).unwrap();
    let unrelated_cert = ca_params("AC NAO RELACIONADA").self_signed(&unrelated_key).unwrap();
    let leaf_cert = leaf_params_cnpj(cnpj)
        .signed_by(&leaf_key, &Issuer::new(inter_p, inter_key))
        .unwrap();

    let pfx_bytes = pack_scrambled_pfx(
        &leaf_key_der,
        &[
            unrelated_cert.der().as_ref(),
            root_cert.der().as_ref(),
            leaf_cert.der().as_ref(),
            inter_cert.der().as_ref(),
        ],
        password,
    );
    ScrambledChainFixture {
        pfx_bytes,
        intermediate_der: inter_cert.der().as_ref().to_vec(),
        root_der: root_cert.der().as_ref().to_vec(),
        unrelated_der: unrelated_cert.der().as_ref().to_vec(),
    }
}

fn pack_scrambled_pfx(leaf_key_der: &[u8], certs_der: &[&[u8]], password: &str) -> Vec<u8> {
    let certs: Vec<_> = certs_der.iter().map(|der| P12Cert::from_der(der).unwrap()).collect();
    let chain = PrivateKeyChain::new(b"chain-id".to_vec(), PrivateKey::from_der(leaf_key_der).unwrap(), certs);
    let mut ks = KeyStore::new();
    ks.add_entry("scrambled", KeyStoreEntry::PrivateKeyChain(chain));
    ks.writer(password)
        .encryption_iterations(1024)
        .mac_iterations(1024)
        .write()
        .unwrap()
}

fn build_secret_bag() -> Vec<u8> {
    let secret_val = der_seq(&[oid_der(OID_DATA), der_wrap(0xA0, &der_wrap(0x04, b"secret"))]);
    der_seq(&[oid_der(OID_SECRET_BAG), der_wrap(0xA0, &secret_val)])
}

pub(super) fn key_bag(pkcs8: &[u8]) -> Vec<u8> {
    der_seq(&[oid_der(OID_KEY_BAG), der_wrap(0xA0, pkcs8)])
}

pub(super) fn shrouded_key_bag(alg: &[u8], ciphertext: &[u8]) -> Vec<u8> {
    let epki = der_seq(&[alg.to_vec(), der_wrap(0x04, ciphertext)]);
    der_seq(&[oid_der(OID_SHROUDED_KEY_BAG), der_wrap(0xA0, &epki)])
}

pub(super) fn cert_bag(cert: &[u8]) -> Vec<u8> {
    let x509 = der_seq(&[oid_der(OID_X509_CERT), der_wrap(0xA0, &der_wrap(0x04, cert))]);
    der_seq(&[oid_der(OID_CERT_BAG), der_wrap(0xA0, &x509)])
}

pub(super) fn data_ci(bags: &[Vec<u8>]) -> Vec<u8> {
    let safe_contents = der_wrap(0x04, &der_seq(bags));
    der_seq(&[oid_der(OID_DATA), der_wrap(0xA0, &safe_contents)])
}

/// A `ContentInfo` with a type and no content.
pub(super) fn empty_ci(oid: &str) -> Vec<u8> {
    der_seq(&[oid_der(oid)])
}

pub(super) fn encrypted_data_ci(alg_der: &[u8], ciphertext: &[u8]) -> Vec<u8> {
    let eci = der_seq(&[oid_der(OID_DATA), alg_der.to_vec(), der_wrap(0x80, ciphertext)]);
    let enc_data = der_seq(&[0u64.to_der().unwrap(), eci]);
    der_seq(&[oid_der(OID_ENCRYPTED_DATA), der_wrap(0xA0, &enc_data)])
}

pub(super) fn build_sha256_mac(auth_safe_bytes: &[u8], password: &str, iterations: i32) -> Vec<u8> {
    let salt = b"saltsalt";
    let key = kdf::derive_key_utf8::<Sha256>(password, salt, Pkcs12KeyType::Mac, iterations, 32).unwrap();
    let mut mac = Hmac::<Sha256>::new_from_slice(&key).unwrap();
    mac.update(auth_safe_bytes);
    let digest = mac.finalize().into_bytes();
    let alg_id = der_seq(&[oid_der(OID_SHA256)]);
    let digest_info = der_seq(&[alg_id, der_wrap(0x04, &digest)]);
    der_seq(&[
        digest_info,
        der_wrap(0x04, salt),
        u64::try_from(iterations).unwrap().to_der().unwrap(),
    ])
}

/// A complete file around `content_infos`, with a MAC of one iteration.
pub(super) fn pfx_of(content_infos: &[Vec<u8>], password: &str) -> Vec<u8> {
    let auth_safe = der_seq(content_infos);
    let mac = build_sha256_mac(&auth_safe, password, 1);
    wrap_pfx_raw_safe(&auth_safe, Some(mac))
}

pub(super) fn wrap_pfx_raw_safe(auth_safe_bytes: &[u8], mac_data: Option<Vec<u8>>) -> Vec<u8> {
    let auth_safe_ci = der_seq(&[oid_der(OID_DATA), der_wrap(0xA0, &der_wrap(0x04, auth_safe_bytes))]);
    let mut parts = vec![3u64.to_der().unwrap(), auth_safe_ci];
    if let Some(mac) = mac_data {
        parts.push(mac);
    }
    der_seq(&parts)
}

pub(super) fn ca_params(cn: &str) -> CertificateParams {
    let mut p = CertificateParams::default();
    p.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    p.distinguished_name.push(DnType::CommonName, cn);
    p.not_before = date_time_ymd(2025, 1, 1);
    p.not_after = date_time_ymd(2032, 12, 31);
    p.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    p
}

pub(super) fn leaf_params_cnpj(cnpj: &str) -> CertificateParams {
    let mut p = CertificateParams::default();
    p.is_ca = IsCa::ExplicitNoCa;
    p.distinguished_name.push(DnType::CommonName, "LEAF TESTE");
    p.not_before = date_time_ymd(2026, 1, 1);
    p.not_after = date_time_ymd(2028, 12, 31);
    p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    let val = Utf8StringRef::new(cnpj).unwrap().to_der().unwrap();
    let other_body = [OID_ICP_BRASIL_CNPJ.to_der().unwrap(), der_wrap(0xA0, &val)].concat();
    let san = der_wrap(0x30, &der_wrap(0xA0, &other_body));
    p.custom_extensions
        .push(CustomExtension::from_oid_content(&[2, 5, 29, 17], san));
    p
}

pub(super) fn oid_der(oid: &str) -> Vec<u8> {
    ObjectIdentifier::new_unwrap(oid).to_der().unwrap()
}

pub(super) fn der_seq(items: &[Vec<u8>]) -> Vec<u8> {
    der_wrap(0x30, &items.concat())
}

pub(super) fn der_wrap(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    if body.len() < 0x80 {
        out.push(body.len() as u8);
    } else {
        let bytes = body.len().to_be_bytes();
        let start = bytes.iter().position(|&b| b != 0).unwrap_or(bytes.len() - 1);
        out.push(0x80 | ((bytes.len() - start) as u8));
        out.extend_from_slice(&bytes[start..]);
    }
    out.extend_from_slice(body);
    out
}
