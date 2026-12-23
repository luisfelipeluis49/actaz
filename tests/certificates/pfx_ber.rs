//! PKCS#12 files in BER: indefinite lengths and segmented OCTET STRINGs in every layer (#455).

use std::process::Command;

use app::services::certificates::CertificateError;

use super::pfx::open_test_pfx;
use super::pfx_fixtures::{
    OID_DATA, OID_ENCRYPTED_DATA, build_sha256_mac, cert_bag, der_wrap, leaf_params_cnpj, oid_der, pbes2_encrypt,
};
use super::pfx_openssl::TempDir;
use super::pfx_selection::{TestCa, rsa_keys};

const PASSWORD: &str = "Açaí-Ção#2026";
const OID_SHROUDED_KEY_BAG: &str = "1.2.840.113549.1.12.10.1.2";
const VERSION_0: &[u8] = &[0x02, 1, 0];
const VERSION_3: &[u8] = &[0x02, 1, 3];

/// A constructed element with an indefinite length.
fn ber(tag: u8, items: &[&[u8]]) -> Vec<u8> {
    [&[tag, 0x80], items.concat().as_slice(), &[0, 0]].concat()
}

/// Content cut into OCTET STRINGs, under the tag of a constructed string.
fn segmented(tag: u8, content: &[u8], segment_len: usize) -> Vec<u8> {
    let segments: Vec<_> = content.chunks(segment_len).map(|part| der_wrap(0x04, part)).collect();
    ber(tag, &[&segments.concat()])
}

fn content_info(oid: &str, content: &[u8]) -> Vec<u8> {
    ber(0x30, &[&oid_der(oid), &ber(0xA0, &[content])])
}

struct BerFile {
    bytes: Vec<u8>,
    leaf_der: Vec<u8>,
    ca_der: Vec<u8>,
}

fn ber_file(segment_len: usize) -> BerFile {
    let ca = TestCa::new("AC TESTE BER");
    let leaf_der = ca
        .issue(&leaf_params_cnpj("11222333000181"), &rsa_keys()[0])
        .der()
        .to_vec();
    let ca_der = ca.certificate().der().to_vec();

    let (alg, ciphertext) = pbes2_encrypt(PASSWORD, 2048, &rsa_keys()[0].pkcs8);
    let encrypted_key = ber(0x30, &[&alg, &segmented(0x24, &ciphertext, segment_len)]);
    let key_bag = ber(0x30, &[&oid_der(OID_SHROUDED_KEY_BAG), &ber(0xA0, &[&encrypted_key])]);
    let key_safe = ber(0x30, &[&key_bag]);

    let certs_safe = ber(0x30, &[&cert_bag(&leaf_der), &cert_bag(&ca_der)]);
    let (alg, ciphertext) = pbes2_encrypt(PASSWORD, 2048, &certs_safe);
    let encrypted_content = segmented(0xA0, &ciphertext, segment_len);
    let encrypted_info = ber(0x30, &[&oid_der(OID_DATA), &alg, &encrypted_content]);
    let encrypted_data = ber(0x30, &[VERSION_0, &encrypted_info]);

    let auth_safe = ber(
        0x30,
        &[
            &content_info(OID_DATA, &segmented(0x24, &key_safe, segment_len)),
            &content_info(OID_ENCRYPTED_DATA, &encrypted_data),
        ],
    );
    let mac = build_sha256_mac(&auth_safe, PASSWORD, 2048);
    let auth_safe_info = content_info(OID_DATA, &segmented(0x24, &auth_safe, segment_len));
    BerFile {
        bytes: ber(0x30, &[VERSION_3, &auth_safe_info, &mac]),
        leaf_der,
        ca_der,
    }
}

#[tokio::test]
async fn opens_ber_files_that_openssl_also_reads() {
    for segment_len in [16, 1000, 60_000] {
        let file = ber_file(segment_len);
        assert_openssl_reads(&file.bytes);
        let loaded = open_test_pfx(file.bytes, PASSWORD).await.expect("open BER file");
        assert_eq!(loaded.info().leaf_der, file.leaf_der);
        assert_eq!(loaded.info().chain_der, [file.ca_der]);
    }
}

#[tokio::test]
async fn a_ber_file_keeps_the_answers_for_a_wrong_password_and_for_damage() {
    let file = ber_file(1000).bytes;
    let wrong_password = open_test_pfx(file.clone(), "outra").await.unwrap_err();
    assert_eq!(wrong_password, CertificateError::WrongPassword);
    let cut = file[..file.len() - 1].to_vec();
    let trailing = [file.as_slice(), &[0]].concat();
    for damaged in [cut, trailing] {
        let error = open_test_pfx(damaged, PASSWORD).await.unwrap_err();
        assert_eq!(error, CertificateError::MalformedPfx);
    }
}

/// An independent reader accepts the file, so the fixture is valid BER with a correct MAC.
fn assert_openssl_reads(file: &[u8]) {
    let dir = TempDir::new();
    let out = Command::new("openssl")
        .args(["pkcs12", "-noout", "-passin", "env:ACTAZ_TEST_PFX_PASSWORD", "-in"])
        .arg(dir.write("ber.pfx", file))
        .env("ACTAZ_TEST_PFX_PASSWORD", PASSWORD)
        .output()
        .expect("run openssl");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}
