//! In-memory ICP-Brasil A1 test certificate and PFX fixtures (invented data only) (#439).

use std::sync::OnceLock;

use app::services::certificates::{OID_ICP_BRASIL_CNPJ, OID_ICP_BRASIL_PF_DATA};
use const_oid::ObjectIdentifier;
use der::Encode;
use der::asn1::{OctetStringRef, Utf8StringRef};
use p12_keystore::{
    Certificate as P12Cert, EncryptionAlgorithm, KeyStore, KeyStoreEntry, MacAlgorithm, PrivateKey, PrivateKeyChain,
};
use pkcs8::{EncodePrivateKey, LineEnding};
use rcgen::{
    BasicConstraints, CertificateParams, CustomExtension, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, date_time_ymd,
};
use rsa::PrivateKey as RsaPrivateKey;

pub struct GeneratedPfx {
    pub pfx_bytes: Vec<u8>,
    pub ca_pem: String,
    pub ca_der: Vec<u8>,
    pub ca_key_pem: String,
}

pub struct TestCertSpec<'a> {
    pub common_name: &'a str,
    pub tax_id_ext: Option<TaxIdExt<'a>>,
    pub not_before: (i32, u8, u8),
    pub not_after: (i32, u8, u8),
    pub is_ca: bool,
    pub digital_signature: bool,
    pub legacy_pbes1: bool,
    pub password: &'a str,
}

pub enum TaxIdExt<'a> {
    Cnpj(&'a str),
    Cpf(&'a str),
    /// Raw UTF-8 payload for OID 2.16.76.1.3.1 (used to test multibyte UTF-8 boundary safety).
    RawPfUtf8(&'a str),
}

struct CachedKeys {
    ca_key_pem: String,
    leaf_key_pem: String,
    leaf_key_der: Vec<u8>,
    alt_key_der: Vec<u8>,
}

fn cached_rsa_keys() -> &'static CachedKeys {
    static KEYS: OnceLock<CachedKeys> = OnceLock::new();
    KEYS.get_or_init(|| {
        let mut rng = p12_keystore::rand::rng();
        let ca_key = RsaPrivateKey::new(&mut rng, 2048).expect("ca rsa key");
        let leaf_key = RsaPrivateKey::new(&mut rng, 2048).expect("leaf rsa key");
        let alt_key = RsaPrivateKey::new(&mut rng, 2048).expect("alt rsa key");
        let ca_key_pem = ca_key.to_pkcs8_pem(LineEnding::LF).expect("ca pem").to_string();
        let leaf_key_pem = leaf_key.to_pkcs8_pem(LineEnding::LF).expect("leaf pem").to_string();
        let leaf_key_der = leaf_key.to_pkcs8_der().expect("leaf der").as_bytes().to_vec();
        let alt_key_der = alt_key.to_pkcs8_der().expect("alt der").as_bytes().to_vec();
        CachedKeys {
            ca_key_pem,
            leaf_key_pem,
            leaf_key_der,
            alt_key_der,
        }
    })
}

/// Generates a malformed PFX whose private key does NOT match the leaf certificate's public key.
pub fn generate_mismatched_key_pfx(cnpj: &str, password: &str) -> Vec<u8> {
    let keys = cached_rsa_keys();
    let ca_key_pair = KeyPair::from_pem(&keys.ca_key_pem).expect("ca keypair");
    let ca_params = build_ca_params();
    let ca_cert = ca_params.self_signed(&ca_key_pair).expect("ca self signed");
    let issuer = Issuer::new(ca_params, ca_key_pair);

    let leaf_key_pair = KeyPair::from_pem(&keys.leaf_key_pem).expect("leaf keypair");
    let leaf_params = build_leaf_params(&TestCertSpec {
        common_name: "ESCRITORIO MODELO ADVOGADOS",
        tax_id_ext: Some(TaxIdExt::Cnpj(cnpj)),
        not_before: (2026, 1, 1),
        not_after: (2028, 12, 31),
        is_ca: false,
        digital_signature: true,
        legacy_pbes1: false,
        password,
    });
    let leaf_cert = leaf_params.signed_by(&leaf_key_pair, &issuer).expect("sign leaf");
    pack_pfx(
        &keys.alt_key_der,
        leaf_cert.der().as_ref(),
        ca_cert.der().as_ref(),
        password,
        false,
    )
}

/// Builds a minimal ASN.1 DER PFX whose EncryptedData bag specifies PBES2 + scrypt (`1.3.6.1.4.1.11591.4.11`).
pub fn generate_pfx_with_scrypt_kdf() -> Vec<u8> {
    let oid_data = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1").to_der().unwrap();
    let oid_enc = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.6").to_der().unwrap();
    let oid_pbes2 = ObjectIdentifier::new_unwrap("1.2.840.113549.1.5.13").to_der().unwrap();
    let oid_scrypt = ObjectIdentifier::new_unwrap("1.3.6.1.4.1.11591.4.11").to_der().unwrap();
    let kdf_alg = der_wrap(0x30, &[oid_scrypt, der_wrap(0x30, &[])].concat());
    let enc_scheme = der_wrap(0x30, &oid_data);
    let pbes2_params = der_wrap(0x30, &[kdf_alg, enc_scheme].concat());
    let content_alg = der_wrap(0x30, &[oid_pbes2, pbes2_params].concat());
    let eci = der_wrap(
        0x30,
        &[oid_data.clone(), content_alg, der_wrap(0x80, &[0u8; 16])].concat(),
    );
    let enc_data = der_wrap(0x30, &[vec![0x02, 0x01, 0x00], eci].concat());
    let bag_ci = der_wrap(0x30, &[oid_enc, der_wrap(0xA0, &enc_data)].concat());
    let auth_safe_bytes = der_wrap(0x30, &bag_ci);
    let auth_safe_ci = der_wrap(
        0x30,
        &[oid_data, der_wrap(0xA0, &der_wrap(0x04, &auth_safe_bytes))].concat(),
    );
    der_wrap(0x30, &[vec![0x02, 0x01, 0x03], auth_safe_ci].concat())
}

/// Builds a minimal canonical-DER PFX whose MacData declares `iterations` (e.g. 1,000,000).
pub fn generate_pfx_with_high_mac_iters(iterations: u32) -> Vec<u8> {
    let oid_data = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1").to_der().unwrap();
    let oid_sha256 = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1").to_der().unwrap();
    let empty_safe = der_wrap(0x30, &[]);
    let auth_safe_ci = der_wrap(0x30, &[oid_data, der_wrap(0xA0, &der_wrap(0x04, &empty_safe))].concat());
    let alg_id = der_wrap(0x30, &oid_sha256);
    let digest = der_wrap(0x04, &[0u8; 32]);
    let digest_info = der_wrap(0x30, &[alg_id, digest].concat());
    let salt = der_wrap(0x04, b"12345678");
    let iters = u64::from(iterations).to_der().unwrap();
    let mac_data = der_wrap(0x30, &[digest_info, salt, iters].concat());
    der_wrap(0x30, &[vec![0x02, 0x01, 0x03], auth_safe_ci, mac_data].concat())
}

/// Generates a valid e-CNPJ PFX with caller-chosen MAC and encryption iteration counts.
pub fn generate_ecnpj_pfx_with_iters(cnpj: &str, password: &str, mac_iters: u32, enc_iters: u32) -> Vec<u8> {
    let keys = cached_rsa_keys();
    let ca_key_pair = KeyPair::from_pem(&keys.ca_key_pem).expect("ca keypair");
    let ca_params = build_ca_params();
    let ca_cert = ca_params.self_signed(&ca_key_pair).expect("ca self signed");
    let issuer = Issuer::new(ca_params, ca_key_pair);
    let leaf_key_pair = KeyPair::from_pem(&keys.leaf_key_pem).expect("leaf keypair");
    let leaf_params = build_leaf_params(&TestCertSpec {
        common_name: "ESCRITORIO MODELO ADVOGADOS",
        tax_id_ext: Some(TaxIdExt::Cnpj(cnpj)),
        not_before: (2026, 1, 1),
        not_after: (2028, 12, 31),
        is_ca: false,
        digital_signature: true,
        legacy_pbes1: false,
        password,
    });
    let leaf_cert = leaf_params.signed_by(&leaf_key_pair, &issuer).expect("sign leaf");
    let key = PrivateKey::from_der(&keys.leaf_key_der).expect("p12 key");
    let chain = PrivateKeyChain::new(
        b"iter-key-id".to_vec(),
        key,
        vec![
            P12Cert::from_der(leaf_cert.der().as_ref()).expect("leaf"),
            P12Cert::from_der(ca_cert.der().as_ref()).expect("ca"),
        ],
    );
    let mut ks = KeyStore::new();
    ks.add_entry("actaz-iter", KeyStoreEntry::PrivateKeyChain(chain));
    ks.writer(password)
        .encryption_iterations(enc_iters)
        .mac_iterations(mac_iters)
        .write()
        .expect("write pfx")
}

pub fn generate_ecnpj_pfx(cnpj: &str, password: &str) -> GeneratedPfx {
    generate_pfx(TestCertSpec {
        common_name: "ESCRITORIO MODELO ADVOGADOS:11222333000181",
        tax_id_ext: Some(TaxIdExt::Cnpj(cnpj)),
        not_before: (2026, 1, 1),
        not_after: (2028, 12, 31),
        is_ca: false,
        digital_signature: true,
        legacy_pbes1: false,
        password,
    })
}

pub fn generate_pfx(spec: TestCertSpec<'_>) -> GeneratedPfx {
    let keys = cached_rsa_keys();
    let ca_key_pair = KeyPair::from_pem(&keys.ca_key_pem).expect("ca keypair");
    let ca_params = build_ca_params();
    let ca_cert = ca_params.self_signed(&ca_key_pair).expect("ca self signed");
    let issuer = Issuer::new(ca_params, ca_key_pair);

    let leaf_key_pair = KeyPair::from_pem(&keys.leaf_key_pem).expect("leaf keypair");
    let leaf_params = build_leaf_params(&spec);
    let leaf_cert = leaf_params.signed_by(&leaf_key_pair, &issuer).expect("sign leaf");

    let pfx_bytes = pack_pfx(
        &keys.leaf_key_der,
        leaf_cert.der().as_ref(),
        ca_cert.der().as_ref(),
        spec.password,
        spec.legacy_pbes1,
    );
    GeneratedPfx {
        pfx_bytes,
        ca_pem: ca_cert.pem(),
        ca_der: ca_cert.der().as_ref().to_vec(),
        ca_key_pem: keys.ca_key_pem.clone(),
    }
}

pub fn generate_localhost_server_cert(ca_key_pem: &str) -> (Vec<u8>, Vec<u8>) {
    let ca_key_pair = KeyPair::from_pem(ca_key_pem).expect("ca keypair");
    let issuer = Issuer::new(build_ca_params(), ca_key_pair);
    let server_key = KeyPair::generate().expect("server key");
    let mut params =
        CertificateParams::new(vec!["localhost".to_owned(), "127.0.0.1".to_owned()]).expect("server params");
    params.distinguished_name.push(DnType::CommonName, "localhost");
    params.not_before = date_time_ymd(2026, 1, 1);
    params.not_after = date_time_ymd(2028, 12, 31);
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let cert = params.signed_by(&server_key, &issuer).expect("sign server");
    (cert.der().as_ref().to_vec(), server_key.serialize_der())
}

fn build_ca_params() -> CertificateParams {
    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params
        .distinguished_name
        .push(DnType::CommonName, "AC TESTE ICP-BRASIL");
    params.not_before = date_time_ymd(2025, 1, 1);
    params.not_after = date_time_ymd(2032, 12, 31);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    params
}

fn build_leaf_params(spec: &TestCertSpec<'_>) -> CertificateParams {
    let mut params = CertificateParams::default();
    params.distinguished_name.push(DnType::CommonName, spec.common_name);
    params.not_before = date_time_ymd(spec.not_before.0, spec.not_before.1, spec.not_before.2);
    params.not_after = date_time_ymd(spec.not_after.0, spec.not_after.1, spec.not_after.2);
    params.is_ca = if spec.is_ca {
        IsCa::Ca(BasicConstraints::Unconstrained)
    } else {
        IsCa::ExplicitNoCa
    };
    params.key_usages = if spec.digital_signature {
        vec![KeyUsagePurpose::DigitalSignature, KeyUsagePurpose::ContentCommitment]
    } else {
        vec![KeyUsagePurpose::KeyEncipherment]
    };
    params.extended_key_usages = vec![
        ExtendedKeyUsagePurpose::ClientAuth,
        ExtendedKeyUsagePurpose::EmailProtection,
    ];
    if let Some(ext) = &spec.tax_id_ext {
        params.custom_extensions.push(build_icp_brasil_san_ext(ext));
    }
    params
}

fn build_icp_brasil_san_ext(ext: &TaxIdExt<'_>) -> CustomExtension {
    let (oid, value_der) = match ext {
        TaxIdExt::Cnpj(cnpj) => (
            OID_ICP_BRASIL_CNPJ,
            Utf8StringRef::new(cnpj).expect("utf8").to_der().expect("der"),
        ),
        TaxIdExt::Cpf(cpf) => {
            let payload = format!("01011990{cpf}00000000000000000000000000000000");
            (
                OID_ICP_BRASIL_PF_DATA,
                OctetStringRef::new(payload.as_bytes())
                    .expect("octets")
                    .to_der()
                    .expect("der"),
            )
        }
        TaxIdExt::RawPfUtf8(raw) => (
            OID_ICP_BRASIL_PF_DATA,
            Utf8StringRef::new(raw).expect("utf8").to_der().expect("der"),
        ),
    };
    let san_der = encode_san_other_name(oid, &value_der);
    CustomExtension::from_oid_content(&[2, 5, 29, 17], san_der)
}

fn encode_san_other_name(oid: ObjectIdentifier, value_der: &[u8]) -> Vec<u8> {
    let mut other_body = oid.to_der().expect("oid der");
    other_body.extend_from_slice(&der_wrap(0xA0, value_der));
    let other_name = der_wrap(0xA0, &other_body);
    der_wrap(0x30, &other_name)
}

fn pack_pfx(key_der: &[u8], leaf_der: &[u8], ca_der: &[u8], password: &str, legacy_pbes1: bool) -> Vec<u8> {
    let key = PrivateKey::from_der(key_der).expect("p12 key");
    let leaf = P12Cert::from_der(leaf_der).expect("p12 leaf");
    let ca = P12Cert::from_der(ca_der).expect("p12 ca");
    let chain = PrivateKeyChain::new(b"test-key-id".to_vec(), key, vec![leaf, ca]);
    let mut ks = KeyStore::new();
    ks.add_entry("actaz-test", KeyStoreEntry::PrivateKeyChain(chain));
    let mut writer = ks.writer(password).encryption_iterations(2048).mac_iterations(2048);
    if legacy_pbes1 {
        writer = writer
            .encryption_algorithm(EncryptionAlgorithm::PbeWithShaAnd3KeyTripleDesCbc)
            .mac_algorithm(MacAlgorithm::HmacSha1);
    }
    writer.write().expect("write pfx")
}

fn der_wrap(tag: u8, body: &[u8]) -> Vec<u8> {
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
