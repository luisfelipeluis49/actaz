//! Tests for `services::certificates`: PFX opening, ICP-Brasil validation, mTLS, XMLDSig, and CMS (#439).

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use app::services::certificates::{
    CertificateError, IcpBrasilTaxId, IcpBrasilViolation, LoadedA1Certificate, MAX_PFX_BYTES, SecretBytes, SecretKey32,
    XmlSignatureAlgorithm, c14n, mtls_client_builder, sign_cms_detached_at, sign_xml_enveloped,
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
    TaxIdExt, TestCertSpec, generate_ecnpj_pfx, generate_localhost_server_cert, generate_mismatched_key_pfx,
    generate_pfx,
};

const XMLDSIG_VERIFY_PY: &str = r#"
import sys, base64, hashlib, subprocess, tempfile
from lxml import etree

signed_xml = sys.stdin.read().encode("utf-8")
target_id, hash_alg = sys.argv[1], sys.argv[2]
root = etree.fromstring(signed_xml)
ns = {"ds": "http://www.w3.org/2000/09/xmldsig#"}
sigs = root.findall("ds:Signature", ns)
assert sigs, "missing Signature"
sig = sigs[-1]
signed_info = sig.find("ds:SignedInfo", ns)
digest_b64 = signed_info.find(".//ds:DigestValue", ns).text.strip()
sig_val = base64.b64decode(sig.find("ds:SignatureValue", ns).text.strip())
cert_der = base64.b64decode(sig.find(".//ds:X509Certificate", ns).text.strip())

# Reparse serialized subtrees before C14N so libxml2 preserves inherited ancestor
# namespaces (xmlns:xsi, xmlns:xsd) without its nested-default-namespace xmlns="" bug.
c14n_si = etree.tostring(etree.fromstring(etree.tostring(signed_info)), method="c14n", with_comments=False)
if not target_id:
    root.remove(sig)
    target = root
else:
    target = root.xpath(f"//*[@Id='{target_id}' or @ID='{target_id}' or @id='{target_id}']")[0]
c14n_target = etree.tostring(etree.fromstring(etree.tostring(target)), method="c14n", with_comments=False)
expected = base64.b64encode(hashlib.new(hash_alg, c14n_target).digest()).decode()
assert digest_b64 == expected, f"digest mismatch: {digest_b64} != {expected}"

with tempfile.TemporaryDirectory() as d:
    cert_p, pub_p, si_p, sig_p = f"{d}/c.der", f"{d}/pub.pem", f"{d}/si.bin", f"{d}/sig.bin"
    open(cert_p, "wb").write(cert_der)
    open(si_p, "wb").write(c14n_si)
    open(sig_p, "wb").write(sig_val)
    pub = subprocess.check_output(["openssl", "x509", "-inform", "DER", "-in", cert_p, "-pubkey", "-noout"])
    open(pub_p, "wb").write(pub)
    subprocess.check_call(["openssl", "dgst", f"-{hash_alg}", "-verify", pub_p, "-signature", sig_p, si_p])
"#;

fn fixed_now() -> Timestamp {
    Timestamp::from_second(1_797_950_000).expect("valid timestamp in Dec 2026")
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

#[test]
fn opens_ecnpj_and_ecpf_pfx_including_legacy_pbes1_and_redacts_debug() {
    let cnpj_pfx = generate_ecnpj_pfx("11222333000181", "SegredoA1#2026");
    let loaded = LoadedA1Certificate::open(&cnpj_pfx.pfx_bytes, "SegredoA1#2026", fixed_now()).expect("open e-CNPJ");
    assert_eq!(loaded.info().cnpj(), Some("11222333000181"));
    assert_eq!(loaded.info().cpf(), None);
    assert_eq!(loaded.info().tax_id, IcpBrasilTaxId::Cnpj("11222333000181".to_owned()));
    assert_eq!(loaded.info().issuer_cn.as_deref(), Some("AC TESTE ICP-BRASIL"));
    assert_eq!(loaded.info().chain_der.len(), 1);
    assert!(!loaded.info().serial_number.is_empty());

    let debug_str = format!("{loaded:?}");
    let info_debug = format!("{:?}", loaded.info());
    let tax_debug = format!("{:?}", loaded.info().tax_id);
    for text in [&debug_str, &info_debug, &tax_debug] {
        assert!(text.contains("[REDACTED]"));
        assert!(!text.contains("ESCRITORIO MODELO"));
        assert!(!text.contains("11222333000181"));
        assert!(!text.contains("SegredoA1#2026"));
        assert!(!text.contains("BEGIN PRIVATE KEY"));
    }

    let mut cpf_spec = base_spec("LegacyPassword!1");
    cpf_spec.common_name = "ADVOGADO MODELO:12345678909";
    cpf_spec.tax_id_ext = Some(TaxIdExt::Cpf("12345678909"));
    cpf_spec.legacy_pbes1 = true;
    let cpf_pfx = generate_pfx(cpf_spec);
    let loaded_cpf =
        LoadedA1Certificate::open(&cpf_pfx.pfx_bytes, "LegacyPassword!1", fixed_now()).expect("open e-CPF");
    assert_eq!(loaded_cpf.info().cpf(), Some("12345678909"));
    assert_eq!(loaded_cpf.info().cnpj(), None);
    let cpf_debug = format!("{loaded_cpf:?}");
    assert!(!cpf_debug.contains("ADVOGADO MODELO"));
    assert!(!cpf_debug.contains("12345678909"));
}

#[test]
fn rejects_wrong_password_malformed_and_expired_pfx() {
    let good = generate_ecnpj_pfx("11222333000181", "SenhaCorreta#99");
    let wrong_err = LoadedA1Certificate::open(&good.pfx_bytes, "SenhaErrada#00", fixed_now()).unwrap_err();
    assert_eq!(wrong_err, CertificateError::WrongPassword);
    assert!(!wrong_err.to_string().contains("SenhaErrada"));
    assert!(!wrong_err.to_string().contains("SenhaCorreta"));
    assert_eq!(
        LoadedA1Certificate::open(b"not-a-pfx", "pw", fixed_now()).unwrap_err(),
        CertificateError::MalformedPfx
    );

    let mut expired_spec = base_spec("pw");
    expired_spec.not_before = (2024, 1, 1);
    expired_spec.not_after = (2025, 12, 31);
    let expired = generate_pfx(expired_spec);
    assert!(matches!(
        LoadedA1Certificate::open(&expired.pfx_bytes, "pw", fixed_now()),
        Err(CertificateError::Expired { .. })
    ));

    let mut future_spec = base_spec("pw");
    future_spec.not_before = (2027, 6, 1);
    future_spec.not_after = (2028, 6, 1);
    let future = generate_pfx(future_spec);
    assert!(matches!(
        LoadedA1Certificate::open(&future.pfx_bytes, "pw", fixed_now()),
        Err(CertificateError::NotYetValid { .. })
    ));
}

#[test]
fn rejects_non_icp_brasil_shapes_and_redacts_secrets() {
    let mut no_san = base_spec("pw");
    no_san.tax_id_ext = None;
    assert_eq!(
        LoadedA1Certificate::open(&generate_pfx(no_san).pfx_bytes, "pw", fixed_now()).unwrap_err(),
        CertificateError::NotIcpBrasil(IcpBrasilViolation::MissingTaxIdExtension)
    );

    let mut ca_leaf = base_spec("pw");
    ca_leaf.is_ca = true;
    assert_eq!(
        LoadedA1Certificate::open(&generate_pfx(ca_leaf).pfx_bytes, "pw", fixed_now()).unwrap_err(),
        CertificateError::NotIcpBrasil(IcpBrasilViolation::CertificateAuthorityNotAllowed)
    );

    let mut no_dsig = base_spec("pw");
    no_dsig.digital_signature = false;
    assert_eq!(
        LoadedA1Certificate::open(&generate_pfx(no_dsig).pfx_bytes, "pw", fixed_now()).unwrap_err(),
        CertificateError::NotIcpBrasil(IcpBrasilViolation::MissingDigitalSignatureKeyUsage)
    );

    let s = SecretBytes::from_string("pin-secret".to_owned());
    let k = SecretKey32::new([0x5A; 32]);
    assert_eq!(format!("{s:?}"), "[REDACTED]");
    assert_eq!(format!("{k:?}"), "[REDACTED]");
}

#[tokio::test]
async fn mutual_tls_identity_authenticates_against_local_rustls_server() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let pfx = generate_ecnpj_pfx("11222333000181", "MtlsPass#1");
    let loaded = LoadedA1Certificate::open(&pfx.pfx_bytes, "MtlsPass#1", fixed_now()).expect("open");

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

#[test]
fn enveloped_xmldsig_verified_independently_by_lxml_c14n_and_openssl() {
    let pfx = generate_ecnpj_pfx("11222333000181", "XmlSign#2026");
    let loaded = LoadedA1Certificate::open(&pfx.pfx_bytes, "XmlSign#2026", fixed_now()).expect("open");
    let dps_id = "DPS355030821122233300018100001000000000000001";
    let dps_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<DPS xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.01\">\
<infDPS Id=\"{dps_id}\"><tpAmb>2</tpAmb><xDescServ>Honorarios &amp; assessoria &lt;juridica&gt;</xDescServ></infDPS>\
</DPS>"
    );

    for (alg, openssl_flag) in [
        (XmlSignatureAlgorithm::RsaSha256, "sha256"),
        (XmlSignatureAlgorithm::RsaSha1, "sha1"),
    ] {
        let signed = sign_xml_enveloped(&loaded, &dps_xml, dps_id, alg).expect("sign xml");
        assert!(signed.contains("<Signature xmlns=\"http://www.w3.org/2000/09/xmldsig#\">"));
        assert!(!signed.contains("<ds:Signature"));
        assert!(signed.contains("</infDPS><Signature"));
        verify_xmldsig_independently(&signed, dps_id, openssl_flag);
    }
}

fn verify_xmldsig_independently(signed_xml: &str, target_id: &str, hash_alg: &str) {
    let mut child = Command::new("python3")
        .args(["-c", XMLDSIG_VERIFY_PY, target_id, hash_alg])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn python3");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(signed_xml.as_bytes())
        .expect("stdin");
    let out = child.wait_with_output().expect("wait");
    assert!(
        out.status.success(),
        "independent XMLDSig check failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn detached_cms_signature_verified_independently_by_openssl_cms() {
    let pfx = generate_ecnpj_pfx("11222333000181", "CmsPass#2026");
    let loaded = LoadedA1Certificate::open(&pfx.pfx_bytes, "CmsPass#2026", fixed_now()).expect("open");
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

#[test]
fn xmldsig_with_root_prefixed_namespaces_and_xml_lang_matches_lxml() {
    let pfx = generate_ecnpj_pfx("11222333000181", "SpXml#2026");
    let loaded = LoadedA1Certificate::open(&pfx.pfx_bytes, "SpXml#2026", fixed_now()).expect("open");
    let sp_batch = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<PedidoEnvioLoteRPS xmlns=\"http://www.prefeitura.sp.gov.br/nfe\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\">\
<Cabecalho Versao=\"1\"><CPFCNPJRemetente><CNPJ>11222333000181</CNPJ></CPFCNPJRemetente></Cabecalho>\
</PedidoEnvioLoteRPS>";
    let signed_root = sign_xml_enveloped(&loaded, sp_batch, "", XmlSignatureAlgorithm::RsaSha1).expect("sign sp");
    verify_xmldsig_independently(&signed_root, "", "sha1");

    let child_xml = "<Envelope xmlns=\"urn:env\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
<Payload Id=\"p1\"><Amount>100</Amount></Payload></Envelope>";
    let signed_child = sign_xml_enveloped(&loaded, child_xml, "p1", XmlSignatureAlgorithm::RsaSha256).expect("sign");
    verify_xmldsig_independently(&signed_child, "p1", "sha256");

    let with_lang = "<Root xmlns=\"urn:r\" xml:lang=\"pt-BR\"><Child Id=\"c1\">ok</Child></Root>";
    let c14n_child = c14n::canonicalize_element(with_lang, "c1", false).expect("c14n xml:lang");
    assert_eq!(
        c14n_child,
        "<Child xmlns=\"urn:r\" Id=\"c1\" xml:lang=\"pt-BR\">ok</Child>"
    );
}

#[test]
fn c14n_preserves_signed_child_and_distinct_prefixes_and_rejects_bad_ids() {
    let pfx = generate_ecnpj_pfx("11222333000181", "C14n#2026");
    let loaded = LoadedA1Certificate::open(&pfx.pfx_bytes, "C14n#2026", fixed_now()).expect("open");

    let signed_child = "<Batch xmlns=\"urn:b\"><Item><Signature xmlns=\"http://www.w3.org/2000/09/xmldsig#\"><SignedInfo></SignedInfo></Signature></Item></Batch>";
    let outer = sign_xml_enveloped(&loaded, signed_child, "", XmlSignatureAlgorithm::RsaSha256).expect("sign batch");
    verify_xmldsig_independently(&outer, "", "sha256");
    assert_eq!(
        sign_xml_enveloped(&loaded, &outer, "", XmlSignatureAlgorithm::RsaSha256).unwrap_err(),
        CertificateError::AlreadySigned
    );

    let same_uri = "<Root xmlns:a=\"urn:same\" xmlns:b=\"urn:same\"><a:Item b:k=\"1\" a:m=\"2\"/></Root>";
    let canon = c14n::canonicalize_element(same_uri, "", false).expect("c14n same uri");
    assert!(canon.contains("<a:Item b:k=\"1\" a:m=\"2\"></a:Item>"), "got: {canon}");

    let dup_xml = "<Root><A Id=\"dup\"/><B id=\"dup\"/></Root>";
    assert_eq!(
        sign_xml_enveloped(&loaded, dup_xml, "dup", XmlSignatureAlgorithm::RsaSha256).unwrap_err(),
        CertificateError::DuplicateXmlId("dup".to_owned())
    );
    assert_eq!(
        sign_xml_enveloped(&loaded, dup_xml, "bad\"id", XmlSignatureAlgorithm::RsaSha256).unwrap_err(),
        CertificateError::InvalidXmlId("bad\"id".to_owned())
    );
}

#[tokio::test]
async fn hardens_pfx_size_key_match_multibyte_cpf_and_open_async() {
    let oversized = vec![0u8; MAX_PFX_BYTES + 1];
    assert_eq!(
        LoadedA1Certificate::open(&oversized, "pw", fixed_now()).unwrap_err(),
        CertificateError::PfxTooLarge {
            max_bytes: MAX_PFX_BYTES
        }
    );

    let mismatched = generate_mismatched_key_pfx("11222333000181", "pw");
    assert_eq!(
        LoadedA1Certificate::open(&mismatched, "pw", fixed_now()).unwrap_err(),
        CertificateError::KeyCertMismatch
    );

    // Byte index 8 falls inside multibyte UTF-8 char 'á' (0xC3 0xA1); must not panic.
    let mut bad_utf8 = base_spec("pw");
    bad_utf8.tax_id_ext = Some(TaxIdExt::RawPfUtf8("0101199á12345678909"));
    let bad_pfx = generate_pfx(bad_utf8);
    assert_eq!(
        LoadedA1Certificate::open(&bad_pfx.pfx_bytes, "pw", fixed_now()).unwrap_err(),
        CertificateError::NotIcpBrasil(IcpBrasilViolation::MissingTaxIdExtension)
    );

    let good = generate_ecnpj_pfx("11222333000181", "AsyncPw#1");
    let opened = LoadedA1Certificate::open_async(
        SecretBytes::new(good.pfx_bytes),
        SecretBytes::from_string("AsyncPw#1".to_owned()),
        fixed_now(),
    )
    .await
    .expect("open_async");
    assert_eq!(opened.info().cnpj(), Some("11222333000181"));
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
