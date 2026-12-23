//! Tests for PKCS#12 opening, pre-KDF algorithm/iteration guards, ICP-Brasil shape (including alphanumeric CNPJ),
//! Debug redaction, mTLS, and detached CMS (#439, #436).

use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use app::services::certificates::{
    CertificateError, IcpBrasilTaxId, IcpBrasilViolation, LoadedA1Certificate, MAX_PFX_BYTES, MAX_PFX_WAITERS,
    PfxOpenGate, SecretBytes, SecretKey32, mtls_client_builder, sign_cms_detached_at,
};
use laravel::http::client::reqwest;
use laravel::time::Timestamp;
use rustls::RootCertStore;
use rustls::server::WebPkiClientVerifier;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

use crate::common::certs::{
    TaxIdExt, TestCertSpec, generate_ecnpj_pfx, generate_ecnpj_pfx_with_iters, generate_localhost_server_cert,
    generate_mismatched_key_pfx, generate_pfx, generate_pfx_with_high_mac_iters, generate_pfx_with_scrypt_kdf,
};

use super::pfx_fixtures::{
    pfx_exceeding_cumulative_budget, pfx_with_expensive_bag_inside_cheap_encrypted_data, pfx_with_pbes1_iters,
    pfx_with_pbkdf2_iters, pfx_with_secret_bag_inside_cheap_encrypted_data, pfx_with_top_level_secret_bag,
    scrambled_3_cert_chain_pfx,
};

pub(super) fn fixed_now() -> Timestamp {
    Timestamp::from_second(1_797_950_000).expect("valid timestamp in Dec 2026")
}

pub(super) async fn open_test_pfx(bytes: Vec<u8>, pw: &str) -> Result<LoadedA1Certificate, CertificateError> {
    LoadedA1Certificate::open_async(
        SecretBytes::new(bytes),
        SecretBytes::from_string(pw.to_owned()),
        fixed_now(),
    )
    .await
}

fn base_spec(password: &str) -> TestCertSpec<'_> {
    TestCertSpec {
        common_name: "TESTE ADVOGADOS",
        tax_id_ext: Some(TaxIdExt::Cnpj("11222333000181")),
        not_before: (2026, 1, 1),
        not_after: (2028, 12, 31),
        is_ca: false,
        digital_signature: true,
        legacy_pbes1: false,
        password,
    }
}

#[tokio::test]
async fn opens_numeric_and_alphanumeric_ecnpj_and_legacy_ecpf_with_redacted_debug() {
    let cnpj_pfx = generate_ecnpj_pfx("11222333000181", "SegredoA1#2026");
    let loaded = open_test_pfx(cnpj_pfx.pfx_bytes, "SegredoA1#2026")
        .await
        .expect("open e-CNPJ");
    assert_eq!(loaded.info().cnpj(), Some("11222333000181"));
    assert_eq!(loaded.info().tax_id, IcpBrasilTaxId::Cnpj("11222333000181".to_owned()));
    assert_eq!(loaded.info().issuer_cn.as_deref(), Some("AC TESTE ICP-BRASIL"));
    assert_eq!(loaded.info().chain_der.len(), 1);
    for text in [
        format!("{loaded:?}"),
        format!("{:?}", loaded.info()),
        format!("{:?}", loaded.info().tax_id),
    ] {
        assert!(text.contains("[REDACTED]"));
        assert!(!text.contains("ESCRITORIO MODELO"));
        assert!(!text.contains("11222333000181"));
        assert!(!text.contains("SegredoA1#2026"));
    }

    // Alphanumeric CNPJ (ADR 0042 / Receita Federal manual example 12.ABC.345/01DE-35)
    let alpha_pfx = generate_ecnpj_pfx("12ABC34501DE35", "Alpha#2026");
    let alpha = open_test_pfx(alpha_pfx.pfx_bytes, "Alpha#2026")
        .await
        .expect("alpha e-CNPJ");
    assert_eq!(alpha.info().cnpj(), Some("12ABC34501DE35"));
    assert!(!format!("{alpha:?}").contains("12ABC34501DE35"));

    let bad_alpha = generate_ecnpj_pfx("12ABC34501DE36", "Alpha#2026");
    assert_eq!(
        open_test_pfx(bad_alpha.pfx_bytes, "Alpha#2026").await.unwrap_err(),
        CertificateError::NotIcpBrasil(IcpBrasilViolation::MissingTaxIdExtension)
    );
}

#[tokio::test]
async fn opens_legacy_pbes1_ecpf_and_rejects_password_expiry_and_size_errors() {
    let mut cpf_spec = base_spec("LegacyPassword!1");
    cpf_spec.common_name = "ADVOGADO MODELO:12345678909";
    cpf_spec.tax_id_ext = Some(TaxIdExt::Cpf("12345678909"));
    cpf_spec.legacy_pbes1 = true;
    let loaded_cpf = open_test_pfx(generate_pfx(cpf_spec).pfx_bytes, "LegacyPassword!1")
        .await
        .expect("open e-CPF");
    assert_eq!(loaded_cpf.info().cpf(), Some("12345678909"));
    assert!(!format!("{loaded_cpf:?}").contains("12345678909"));

    let good = generate_ecnpj_pfx("11222333000181", "SenhaCorreta#99");
    let wrong_err = open_test_pfx(good.pfx_bytes, "SenhaErrada#00").await.unwrap_err();
    assert_eq!(wrong_err, CertificateError::WrongPassword);
    assert!(!wrong_err.to_string().contains("SenhaErrada"));
    assert_eq!(
        open_test_pfx(b"not-a-pfx".to_vec(), "pw").await.unwrap_err(),
        CertificateError::MalformedPfx
    );
    assert_eq!(
        open_test_pfx(vec![0u8; MAX_PFX_BYTES + 1], "pw").await.unwrap_err(),
        CertificateError::PfxTooLarge {
            max_bytes: MAX_PFX_BYTES
        }
    );
}

#[tokio::test]
async fn rejects_expired_and_not_yet_valid_pfx() {
    let mut expired = base_spec("pw");
    expired.not_before = (2024, 1, 1);
    expired.not_after = (2025, 12, 31);
    assert!(matches!(
        open_test_pfx(generate_pfx(expired).pfx_bytes, "pw").await,
        Err(CertificateError::Expired { .. })
    ));

    let mut future = base_spec("pw");
    future.not_before = (2027, 6, 1);
    future.not_after = (2028, 6, 1);
    assert!(matches!(
        open_test_pfx(generate_pfx(future).pfx_bytes, "pw").await,
        Err(CertificateError::NotYetValid { .. })
    ));
}

#[tokio::test]
async fn pre_kdf_guard_refuses_scrypt_high_iterations_key_mismatch_and_multibyte_cpf() {
    assert_eq!(
        open_test_pfx(generate_pfx_with_scrypt_kdf(), "pw").await.unwrap_err(),
        CertificateError::UnsupportedPfxAlgorithm
    );
    assert_eq!(
        open_test_pfx(generate_pfx_with_high_mac_iters(1_000_000), "pw")
            .await
            .unwrap_err(),
        CertificateError::ExcessiveKdfWork
    );
    let mismatched = generate_mismatched_key_pfx("11222333000181", "pw");
    assert_eq!(
        open_test_pfx(mismatched, "pw").await.unwrap_err(),
        CertificateError::KeyCertMismatch
    );
    // Byte index 8 falls inside multibyte UTF-8 char 'á' (0xC3 0xA1); must not panic.
    let mut bad_utf8 = base_spec("pw");
    bad_utf8.tax_id_ext = Some(TaxIdExt::RawPfUtf8("0101199á12345678909"));
    assert_eq!(
        open_test_pfx(generate_pfx(bad_utf8).pfx_bytes, "pw").await.unwrap_err(),
        CertificateError::NotIcpBrasil(IcpBrasilViolation::MissingTaxIdExtension)
    );
}

#[tokio::test]
async fn opens_normal_pfx_across_brazilian_ca_and_openssl_iteration_counts() {
    for iters in [1, 1024, 2048, 10_000, 100_000] {
        let bytes = generate_ecnpj_pfx_with_iters("11222333000181", "CaIter#2026", iters, iters);
        let loaded = open_test_pfx(bytes, "CaIter#2026")
            .await
            .unwrap_or_else(|e| panic!("expected valid PFX at {iters} iterations, got {e:?}"));
        assert_eq!(loaded.info().cnpj(), Some("11222333000181"));
    }
}

#[tokio::test]
async fn refuses_pbkdf2_pbes1_cumulative_limits_secret_bag_and_nested_encrypted_bypasses() {
    assert_eq!(
        open_test_pfx(pfx_with_pbkdf2_iters(350_000), "pw").await.unwrap_err(),
        CertificateError::ExcessiveKdfWork
    );
    assert_eq!(
        open_test_pfx(pfx_with_pbes1_iters(350_000), "pw").await.unwrap_err(),
        CertificateError::ExcessiveKdfWork
    );
    assert_eq!(
        open_test_pfx(pfx_exceeding_cumulative_budget("pw"), "pw")
            .await
            .unwrap_err(),
        CertificateError::ExcessiveKdfWork
    );
    assert_eq!(
        open_test_pfx(pfx_with_top_level_secret_bag(), "pw").await.unwrap_err(),
        CertificateError::UnsupportedPfxAlgorithm
    );
    assert_eq!(
        open_test_pfx(pfx_with_expensive_bag_inside_cheap_encrypted_data("pw"), "pw")
            .await
            .unwrap_err(),
        CertificateError::ExcessiveKdfWork
    );
    assert_eq!(
        open_test_pfx(pfx_with_secret_bag_inside_cheap_encrypted_data("pw"), "pw")
            .await
            .unwrap_err(),
        CertificateError::UnsupportedPfxAlgorithm
    );
}

#[tokio::test]
async fn orders_chain_leaf_to_root_and_omits_unrelated_certificates() {
    let fixture = scrambled_3_cert_chain_pfx("11222333000181", "Chain#2026");
    let loaded = open_test_pfx(fixture.pfx_bytes, "Chain#2026").await.expect("open");
    assert_eq!(
        loaded.info().chain_der,
        vec![fixture.intermediate_der, fixture.root_der]
    );
    assert!(!loaded.info().chain_der.contains(&fixture.unrelated_der));
}

async fn open_on_gate(
    gate: Arc<PfxOpenGate>,
    bytes: Vec<u8>,
    pw: &'static str,
) -> Result<LoadedA1Certificate, CertificateError> {
    LoadedA1Certificate::open_async_with_gate(
        &gate,
        SecretBytes::new(bytes),
        SecretBytes::from_string(pw.to_owned()),
        fixed_now(),
    )
    .await
}

#[tokio::test]
async fn cancellation_keeps_owned_permit_held_and_waiter_cap_returns_busy() {
    let gate = Arc::new(PfxOpenGate::new(MAX_PFX_WAITERS));
    // 250k MAC + 250k enc is within 300k/600k limits yet keeps spawn_blocking occupied long enough to test abort.
    let slow_pfx = generate_ecnpj_pfx_with_iters("11222333000181", "Slow#2026", 250_000, 250_000);
    let first = tokio::spawn(open_on_gate(Arc::clone(&gate), slow_pfx.clone(), "Slow#2026"));
    for _ in 0..50 {
        if gate.is_busy() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert!(gate.is_busy(), "first task should hold the single PFX permit");
    first.abort();
    let _ = first.await;
    assert!(
        gate.is_busy(),
        "owned permit must stay held inside spawn_blocking after caller future is cancelled"
    );

    let mut waiters = Vec::new();
    for _ in 0..(MAX_PFX_WAITERS + 3) {
        waiters.push(tokio::spawn(open_on_gate(
            Arc::clone(&gate),
            slow_pfx.clone(),
            "WrongPw",
        )));
    }
    let mut saw_busy = false;
    for handle in waiters {
        if matches!(handle.await.expect("join"), Err(CertificateError::Busy)) {
            saw_busy = true;
        }
    }
    assert!(saw_busy, "excess concurrent callers must fail fast with Busy");
}

#[tokio::test]
async fn rejects_non_icp_brasil_shapes_and_redacts_secrets() {
    let mut no_san = base_spec("pw");
    no_san.tax_id_ext = None;
    assert_eq!(
        open_test_pfx(generate_pfx(no_san).pfx_bytes, "pw").await.unwrap_err(),
        CertificateError::NotIcpBrasil(IcpBrasilViolation::MissingTaxIdExtension)
    );
    let mut ca_leaf = base_spec("pw");
    ca_leaf.is_ca = true;
    assert_eq!(
        open_test_pfx(generate_pfx(ca_leaf).pfx_bytes, "pw").await.unwrap_err(),
        CertificateError::NotIcpBrasil(IcpBrasilViolation::CertificateAuthorityNotAllowed)
    );
    let mut no_dsig = base_spec("pw");
    no_dsig.digital_signature = false;
    assert_eq!(
        open_test_pfx(generate_pfx(no_dsig).pfx_bytes, "pw").await.unwrap_err(),
        CertificateError::NotIcpBrasil(IcpBrasilViolation::MissingDigitalSignatureKeyUsage)
    );
    assert_eq!(
        format!("{:?}", SecretBytes::from_string("pin".to_owned())),
        "[REDACTED]"
    );
    assert_eq!(format!("{:?}", SecretKey32::new([0x5A; 32])), "[REDACTED]");
}

#[tokio::test]
async fn mutual_tls_identity_authenticates_against_local_rustls_server() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let pfx = generate_ecnpj_pfx("11222333000181", "MtlsPass#1");
    let loaded = open_test_pfx(pfx.pfx_bytes, "MtlsPass#1").await.expect("open");

    let (port, server_handle) = spawn_mtls_echo_server(&pfx.ca_der, &pfx.ca_key_pem).await;
    let ca_reqwest = reqwest::Certificate::from_der(&pfx.ca_der).expect("ca cert");
    let client = mtls_client_builder(&loaded, Duration::from_secs(5))
        .expect("mtls builder")
        .add_root_certificate(ca_reqwest)
        .build()
        .expect("reqwest client");

    let resp = client
        .get(format!("https://localhost:{port}/ping"))
        .send()
        .await
        .expect("mtls get");
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.expect("body"), "mtls-ok");
    assert_eq!(server_handle.await.expect("server join"), loaded.info().leaf_der);
}

async fn spawn_mtls_echo_server(ca_der: &[u8], ca_key_pem: &str) -> (u16, tokio::task::JoinHandle<Vec<u8>>) {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(ca_der.to_vec())).expect("add root");
    let verifier = WebPkiClientVerifier::builder(Arc::new(roots))
        .build()
        .expect("verifier");
    let (server_cert_der, server_key_der) = generate_localhost_server_cert(ca_key_pem);
    let config = rustls::ServerConfig::builder()
        .with_client_cert_verifier(verifier)
        .with_single_cert(
            vec![CertificateDer::from(server_cert_der)],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(server_key_der)),
        )
        .expect("server config");
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let handle = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut tls = acceptor.accept(stream).await.expect("tls handshake");
        let peer_leaf = tls.get_ref().1.peer_certificates().expect("client cert")[0]
            .as_ref()
            .to_vec();
        let mut buf = [0u8; 512];
        let _ = tls.read(&mut buf).await;
        let _ = tls
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\nConnection: close\r\n\r\nmtls-ok")
            .await;
        let _ = tls.shutdown().await;
        peer_leaf
    });
    (port, handle)
}

#[tokio::test]
async fn detached_cms_signature_verified_independently_by_openssl_cms() {
    let pfx = generate_ecnpj_pfx("11222333000181", "CmsPass#2026");
    let loaded = open_test_pfx(pfx.pfx_bytes, "CmsPass#2026").await.expect("open");
    let payload = b"%PDF-1.7\nInvented petition content for independent OpenSSL CMS verification.\n%%EOF\n";
    let cms_der = sign_cms_detached_at(&loaded, payload, fixed_now()).expect("cms sign");

    let dir = std::env::temp_dir().join(format!("actaz-cms-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let (content_path, sig_path, ca_path) = (dir.join("content.bin"), dir.join("sig.p7s"), dir.join("ca.pem"));
    std::fs::write(&content_path, payload).expect("write content");
    std::fs::write(&sig_path, &cms_der).expect("write sig");
    std::fs::write(&ca_path, &pfx.ca_pem).expect("write ca");

    assert!(run_openssl_cms_verify(&sig_path, &content_path, &ca_path).is_ok());
    let tampered_path = dir.join("tampered.bin");
    let mut tampered = payload.to_vec();
    tampered[0] ^= 0xFF;
    std::fs::write(&tampered_path, &tampered).expect("write tampered");
    assert!(run_openssl_cms_verify(&sig_path, &tampered_path, &ca_path).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

fn run_openssl_cms_verify(sig: &Path, content: &Path, ca: &Path) -> Result<(), String> {
    let out = Command::new("openssl")
        .args(["cms", "-verify", "-inform", "DER", "-binary", "-purpose", "any", "-in"])
        .arg(sig)
        .arg("-content")
        .arg(content)
        .arg("-CAfile")
        .arg(ca)
        .output()
        .expect("run openssl cms");
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}
