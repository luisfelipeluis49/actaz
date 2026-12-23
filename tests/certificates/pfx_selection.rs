//! Which key, certificate and chain the PKCS#12 reader uses, and which files it refuses for that reason (#455).

use std::sync::OnceLock;

use app::services::certificates::CertificateError;
use laravel::time::Timestamp;
use pkcs8::{EncodePrivateKey, LineEnding};
use rcgen::{Certificate, CertificateParams, IsCa, Issuer, KeyPair, date_time_ymd};
use rsa::PrivateKey as RsaPrivateKey;

use super::pfx::open_test_pfx;
use super::pfx_fixtures::{
    OID_DATA, OID_ENCRYPTED_DATA, ca_params, cert_bag, data_ci, der_seq, empty_ci, encrypted_data_ci, key_bag,
    leaf_params_cnpj, pbe_3des_alg, pbes2_encrypt, pfx_of, shrouded_key_bag, wrap_pfx_raw_safe,
};

const CNPJ: &str = "11222333000181";
const OID_SIGNED_DATA: &str = "1.2.840.113549.1.7.2";

pub(super) struct TestKey {
    pub pem: String,
    pub pkcs8: Vec<u8>,
}

/// Two RSA keys, made once for all tests.
pub(super) fn rsa_keys() -> &'static [TestKey; 2] {
    static KEYS: OnceLock<[TestKey; 2]> = OnceLock::new();
    KEYS.get_or_init(|| {
        [(); 2].map(|()| {
            let key = RsaPrivateKey::new(&mut p12_keystore::rand::rng(), 2048).unwrap();
            TestKey {
                pem: key.to_pkcs8_pem(LineEnding::LF).unwrap().to_string(),
                pkcs8: key.to_pkcs8_der().unwrap().as_bytes().to_vec(),
            }
        })
    })
}

pub(super) struct TestCa {
    pub params: CertificateParams,
    pub key: KeyPair,
}

impl TestCa {
    pub fn new(name: &str) -> Self {
        Self {
            params: ca_params(name),
            key: KeyPair::generate().unwrap(),
        }
    }

    pub fn certificate(&self) -> Certificate {
        self.params.self_signed(&self.key).unwrap()
    }

    pub fn issue(&self, params: &CertificateParams, key: &TestKey) -> Certificate {
        let key = KeyPair::from_pem(&key.pem).unwrap();
        params
            .signed_by(&key, &Issuer::from_params(&self.params, &self.key))
            .unwrap()
    }

    /// A certificate for the first test key, valid from January 1st of `from` to January 1st of `until`.
    fn leaf(&self, from: i32, until: i32) -> Vec<u8> {
        self.leaf_for(&rsa_keys()[0], from, until)
    }

    fn leaf_for(&self, key: &TestKey, from: i32, until: i32) -> Vec<u8> {
        let mut params = leaf_params_cnpj(CNPJ);
        params.not_before = date_time_ymd(from, 1, 1);
        params.not_after = date_time_ymd(until, 1, 1);
        self.issue(&params, key).der().to_vec()
    }
}

/// The first test key with `certs`, in this order.
fn file_with(certs: &[Vec<u8>]) -> Vec<u8> {
    let mut bags = vec![key_bag(&rsa_keys()[0].pkcs8)];
    bags.extend(certs.iter().map(|der| cert_bag(der)));
    pfx_of(&[data_ci(&bags)], "pw")
}

async fn error_of(file: Vec<u8>) -> CertificateError {
    open_test_pfx(file, "pw").await.unwrap_err()
}

// The tests read the files as of December 22nd, 2026 (`pfx::fixed_now`).

#[tokio::test]
async fn the_certificate_valid_now_is_used_and_among_several_the_one_that_expires_last() {
    let ca = TestCa::new("AC TESTE");
    let (expired, short, long, future) = (
        ca.leaf(2024, 2026),
        ca.leaf(2026, 2027),
        ca.leaf(2025, 2028),
        ca.leaf(2028, 2031),
    );
    let of_another_key = ca.leaf_for(&rsa_keys()[1], 2026, 2032);
    let mut authority = ca_params("AC TESTE 2");
    authority.not_after = date_time_ymd(2040, 1, 1);
    let ca_with_this_key = ca.issue(&authority, &rsa_keys()[0]).der().to_vec();
    let orders = [
        vec![expired.clone(), long.clone()],
        vec![long.clone(), future.clone()],
        vec![ca_with_this_key, long.clone()],
        vec![future.clone(), short.clone(), long.clone(), expired.clone()],
        vec![of_another_key, expired, long.clone(), short],
    ];
    for certs in orders {
        let loaded = open_test_pfx(file_with(&certs), "pw").await.expect("open");
        assert_eq!(loaded.info().leaf_der, long);
        assert!(loaded.info().chain_der.is_empty());
    }
}

#[tokio::test]
async fn without_a_valid_certificate_the_one_that_expires_last_gives_the_reason() {
    let ca = TestCa::new("AC TESTE");
    let expired = file_with(&[ca.leaf(2023, 2025), ca.leaf(2024, 2026), ca.leaf(2022, 2024)]);
    let new_year_2026 = Timestamp::from_second(1_767_225_600).unwrap();
    assert_eq!(
        error_of(expired).await,
        CertificateError::Expired {
            not_after: new_year_2026
        }
    );
    let future = file_with(&[ca.leaf(2024, 2026), ca.leaf(2028, 2030)]);
    assert!(matches!(error_of(future).await, CertificateError::NotYetValid { .. }));
}

#[tokio::test]
async fn a_second_private_key_is_refused_wherever_it_is_and_before_it_is_decrypted() {
    let leaf = cert_bag(&TestCa::new("AC TESTE").leaf(2026, 2028));
    let [first, second] = rsa_keys().each_ref().map(|key| key_bag(&key.pkcs8));
    // Its iteration count is over the limit: the answer shows that the derivation was not even considered.
    let costly = shrouded_key_bag(&pbe_3des_alg(1_000_000), &[0; 16]);
    let (alg, ciphertext) = pbes2_encrypt("pw", 1, &der_seq(std::slice::from_ref(&second)));
    let files = [
        pfx_of(&[data_ci(&[first.clone(), second, leaf.clone()])], "pw"),
        pfx_of(&[data_ci(&[first.clone(), leaf.clone(), costly])], "pw"),
        pfx_of(&[data_ci(&[first, leaf]), encrypted_data_ci(&alg, &ciphertext)], "pw"),
    ];
    for file in files {
        assert_eq!(error_of(file).await, CertificateError::SeveralPrivateKeys);
    }
}

#[tokio::test]
async fn a_file_without_a_mac_is_refused_whatever_the_password() {
    let leaf = TestCa::new("AC TESTE").leaf(2026, 2028);
    let auth_safe = der_seq(&[data_ci(&[key_bag(&rsa_keys()[0].pkcs8), cert_bag(&leaf)])]);
    for password in ["pw", "outra"] {
        let error = open_test_pfx(wrap_pfx_raw_safe(&auth_safe, None), password).await;
        assert_eq!(error.unwrap_err(), CertificateError::MissingMac);
    }
}

#[tokio::test]
async fn a_content_info_without_content_still_needs_an_accepted_type() {
    let leaf = TestCa::new("AC TESTE").leaf(2026, 2028);
    let content = data_ci(&[key_bag(&rsa_keys()[0].pkcs8), cert_bag(&leaf)]);
    let refused = pfx_of(&[empty_ci(OID_SIGNED_DATA), content.clone()], "pw");
    assert_eq!(error_of(refused).await, CertificateError::UnsupportedPfxAlgorithm);
    let accepted = pfx_of(&[empty_ci(OID_DATA), empty_ci(OID_ENCRYPTED_DATA), content], "pw");
    assert_eq!(open_test_pfx(accepted, "pw").await.unwrap().info().leaf_der, leaf);
}

#[tokio::test]
async fn damaged_content_behind_a_correct_mac_is_not_called_a_wrong_password() {
    let (alg, mut ciphertext) = pbes2_encrypt("pw", 1, &der_seq(&[]));
    ciphertext.truncate(15);
    let file = pfx_of(&[encrypted_data_ci(&alg, &ciphertext)], "pw");
    assert_eq!(error_of(file.clone()).await, CertificateError::MalformedPfx);
    let wrong_password = open_test_pfx(file, "outra").await.unwrap_err();
    assert_eq!(wrong_password, CertificateError::WrongPassword);
}

#[tokio::test]
async fn the_chain_follows_key_identifiers_when_ca_certificates_share_a_name() {
    let (wrong, right) = (TestCa::new("AC MESMO NOME"), TestCa::new("AC MESMO NOME"));
    let (wrong_der, right_der) = (wrong.certificate().der().to_vec(), right.certificate().der().to_vec());
    let mut nameless = TestCa::new("AC MESMO NOME");
    nameless.params.is_ca = IsCa::NoCa; // rcgen then writes no subject key identifier
    let without_id = nameless.certificate().der().to_vec();

    let mut params = leaf_params_cnpj(CNPJ);
    let leaf_without_id = right.issue(&params, &rsa_keys()[0]).der().to_vec();
    params.use_authority_key_identifier_extension = true;
    let leaf = right.issue(&params, &rsa_keys()[0]).der().to_vec();

    let cases = [
        (
            "same key identifier",
            vec![&leaf, &wrong_der, &without_id, &right_der],
            Some(&right_der),
        ),
        (
            "one CA without an identifier",
            vec![&leaf, &wrong_der, &without_id],
            Some(&without_id),
        ),
        ("only another CA of that name", vec![&leaf, &wrong_der], None),
        (
            "no identifier in the leaf",
            vec![&leaf_without_id, &wrong_der, &right_der],
            Some(&wrong_der),
        ),
    ];
    for (case, certs, issuer) in cases {
        let certs: Vec<_> = certs.into_iter().cloned().collect();
        let loaded = open_test_pfx(file_with(&certs), "pw").await.expect("open");
        assert_eq!(loaded.info().chain_der.first(), issuer, "{case}");
        assert_eq!(loaded.info().chain_der.len(), usize::from(issuer.is_some()), "{case}");
    }
}
