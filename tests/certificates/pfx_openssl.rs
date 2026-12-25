//! PKCS#12 files written by the `openssl` program at test time, with invented identities (#455).
//!
//! OpenSSL 3 writes the older formats through its legacy provider: `-legacy` selects what OpenSSL 1.1 uses by
//! default (RC2-40 for certificates, 3DES for the key, SHA-1 for the MAC). The Windows, macOS and Java entries
//! repeat the algorithms and iteration counts of those exporters; they are not files from those systems.

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use app::services::certificates::CertificateError;

use super::pfx::open_test_pfx;
use super::pfx_fixtures::leaf_params_cnpj;
use super::pfx_selection::{TestCa, rsa_keys};

const PASSWORD: &str = "Açaí-Ção#2026";

const EXPORTERS: [(&str, &[&str]); 6] = [
    ("OpenSSL 3", &[]),
    ("OpenSSL 1.1", &["-legacy"]),
    (
        "Windows, TripleDES-SHA1",
        &["-legacy", "-certpbe", "PBE-SHA1-3DES", "-iter", "2000"],
    ),
    (
        "Windows, AES256-SHA256",
        &[
            "-certpbe",
            "AES-256-CBC",
            "-keypbe",
            "AES-256-CBC",
            "-macalg",
            "SHA256",
            "-iter",
            "2000",
        ],
    ),
    ("macOS Keychain", &["-legacy", "-iter", "2048", "-nomaciter"]),
    ("Java 8", &["-legacy", "-iter", "50000"]),
];

struct Identity {
    certs_pem: String,
    leaf_der: Vec<u8>,
    ca_der: Vec<u8>,
}

fn identity() -> &'static Identity {
    static IDENTITY: OnceLock<Identity> = OnceLock::new();
    IDENTITY.get_or_init(|| {
        let ca = TestCa::new("AC TESTE OPENSSL");
        let leaf = ca.issue(&leaf_params_cnpj("11222333000181"), &rsa_keys()[0]);
        let ca = ca.certificate();
        Identity {
            certs_pem: leaf.pem() + &ca.pem(),
            leaf_der: leaf.der().to_vec(),
            ca_der: ca.der().to_vec(),
        }
    })
}

/// A directory of its own for each call, removed at the end.
pub(super) struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "actaz-pfx-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    pub fn write(&self, name: &str, content: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, content).expect("write temp file");
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn export(password: &str, options: &[&str]) -> Vec<u8> {
    let dir = TempDir::new();
    let out = Command::new("openssl")
        .args(["pkcs12", "-export", "-passout", "env:ACTAZ_TEST_PFX_PASSWORD"])
        .env("ACTAZ_TEST_PFX_PASSWORD", password)
        .arg("-inkey")
        .arg(dir.write("key.pem", rsa_keys()[0].pem.as_bytes()))
        .arg("-in")
        .arg(dir.write("certs.pem", identity().certs_pem.as_bytes()))
        .args(options)
        .output()
        .expect("run openssl");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "openssl pkcs12 -export {options:?}: {stderr}");
    out.stdout
}

#[tokio::test]
async fn opens_the_formats_of_common_exporters_with_an_accented_password() {
    for (exporter, options) in EXPORTERS {
        let file = export(PASSWORD, options);
        let loaded = open_test_pfx(file.clone(), PASSWORD)
            .await
            .unwrap_or_else(|error| panic!("{exporter}: {error:?}"));
        assert_eq!(loaded.info().leaf_der, identity().leaf_der, "{exporter}");
        assert_eq!(loaded.info().chain_der, [identity().ca_der.clone()], "{exporter}");
        let without_accents = open_test_pfx(file, "Acai-Cao#2026").await.unwrap_err();
        assert_eq!(without_accents, CertificateError::WrongPassword, "{exporter}");
    }
}

#[tokio::test]
async fn opens_a_password_with_a_character_outside_the_basic_plane() {
    for options in [&[][..], &["-legacy"]] {
        let file = export("Chave🔑2026", options);
        assert!(open_test_pfx(file, "Chave🔑2026").await.is_ok(), "{options:?}");
    }
}

#[tokio::test]
async fn refuses_pbes2_with_3des_for_the_key_or_the_certificates() {
    for option in ["-keypbe", "-certpbe"] {
        let file = export(PASSWORD, &[option, "DES-EDE3-CBC"]);
        let error = open_test_pfx(file, PASSWORD).await.unwrap_err();
        assert_eq!(error, CertificateError::Pbes2TripleDes, "{option}");
    }
}

#[tokio::test]
async fn refuses_a_file_exported_without_a_mac() {
    let error = open_test_pfx(export(PASSWORD, &["-nomac"]), PASSWORD)
        .await
        .unwrap_err();
    assert_eq!(error, CertificateError::MissingMac);
}
