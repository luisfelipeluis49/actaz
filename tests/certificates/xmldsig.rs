//! Independent libxml2 (via lxml + xmlC14NDocDumpMemory) and OpenSSL verification tests for XMLDSig & C14N (#439).

use std::io::Write;
use std::process::{Command, Stdio};

use app::services::certificates::{CertificateError, XmlSignatureAlgorithm, c14n, sign_xml_enveloped};

use crate::common::certs::generate_ecnpj_pfx;

use super::pfx::open_test_pfx;

const XMLDSIG_VERIFY_PY: &str = r##"
import sys, base64, hashlib, subprocess, tempfile, ctypes, ctypes.util
from lxml import etree

signed_xml = sys.stdin.read().encode("utf-8")
target_id, hash_alg = sys.argv[1], sys.argv[2]
expected_uri = "" if not target_id else f"#{target_id}"
root = etree.fromstring(signed_xml)
ns = {"ds": "http://www.w3.org/2000/09/xmldsig#"}
matches = [
    s for s in root.xpath("//ds:Signature", namespaces=ns)
    if s.xpath(f"ds:SignedInfo/ds:Reference[@URI='{expected_uri}']", namespaces=ns)
]
assert len(matches) == 1, f"expected 1 Signature for URI={expected_uri!r}, got {len(matches)}"
sig = matches[0]
signed_info = sig.find("ds:SignedInfo", ns)
digest_b64 = signed_info.find(".//ds:DigestValue", ns).text.strip()
sig_val = base64.b64decode(sig.find("ds:SignatureValue", ns).text.strip())
cert_der = base64.b64decode(sig.find(".//ds:X509Certificate", ns).text.strip())

# Full W3C REC-xml-c14n-20010315 document-subset C14N via libxml2 (handles ancestor xml:* and xmlns:*)
lib = None
candidates = [c for c in [ctypes.util.find_library("xml2"), "libxml2.so.2", "libxml2.so.16"] if c]
last_err = None
for name in candidates:
    try:
        lib = ctypes.CDLL(name)
        break
    except OSError as exc:
        last_err = exc
if lib is None:
    raise RuntimeError(f"libxml2 shared library not found (tried {candidates}): {last_err}")

lib.xmlReadMemory.argtypes = [ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_int]
lib.xmlReadMemory.restype = ctypes.c_void_p
lib.xmlXPathNewContext.argtypes = [ctypes.c_void_p]
lib.xmlXPathNewContext.restype = ctypes.c_void_p
lib.xmlXPathRegisterNs.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_char_p]
lib.xmlXPathRegisterNs.restype = ctypes.c_int
class XmlXPathObject(ctypes.Structure):
    _fields_ = [("type", ctypes.c_int), ("nodesetval", ctypes.c_void_p)]
lib.xmlXPathEvalExpression.argtypes = [ctypes.c_char_p, ctypes.c_void_p]
lib.xmlXPathEvalExpression.restype = ctypes.POINTER(XmlXPathObject)
lib.xmlC14NDocDumpMemory.argtypes = [
    ctypes.c_void_p, ctypes.c_void_p, ctypes.c_int, ctypes.c_void_p, ctypes.c_int, ctypes.POINTER(ctypes.c_char_p)
]
lib.xmlC14NDocDumpMemory.restype = ctypes.c_int
lib.xmlXPathFreeObject.argtypes = [ctypes.POINTER(XmlXPathObject)]
lib.xmlXPathFreeObject.restype = None
lib.xmlXPathFreeContext.argtypes = [ctypes.c_void_p]
lib.xmlXPathFreeContext.restype = None
lib.xmlFreeDoc.argtypes = [ctypes.c_void_p]
lib.xmlFreeDoc.restype = None

def c14n_xpath(doc_bytes, expr):
    doc = lib.xmlReadMemory(doc_bytes, len(doc_bytes), b"doc.xml", None, 0)
    assert doc, "xmlReadMemory returned NULL"
    ctx = lib.xmlXPathNewContext(doc)
    lib.xmlXPathRegisterNs(ctx, b"ds", b"http://www.w3.org/2000/09/xmldsig#")
    obj = lib.xmlXPathEvalExpression(expr.encode("utf-8"), ctx)
    out = ctypes.c_char_p()
    n = lib.xmlC14NDocDumpMemory(doc, obj.contents.nodesetval, 0, None, 0, ctypes.byref(out))
    assert n >= 0, f"xmlC14NDocDumpMemory failed for {expr}"
    data = out.value[:n]
    lib.xmlXPathFreeObject(obj)
    lib.xmlXPathFreeContext(ctx)
    lib.xmlFreeDoc(doc)
    return data

si_sel = f"//ds:Signature[ds:SignedInfo/ds:Reference[@URI='{expected_uri}']]/ds:SignedInfo"
c14n_si = c14n_xpath(signed_xml, f"({si_sel} | {si_sel}//@* | {si_sel}//node() | {si_sel}//namespace::*)")

if not target_id:
    sig_excl = f"ancestor-or-self::ds:Signature[ds:SignedInfo/ds:Reference[@URI='']]"
    t_expr = f"(//*[not({sig_excl})] | //*[not({sig_excl})]/@* | //*[not({sig_excl})]/text() | //*[not({sig_excl})]/processing-instruction() | //*[not({sig_excl})]/namespace::*)"
    c14n_target = c14n_xpath(signed_xml, t_expr)
else:
    t_sel = f"//*[@Id='{target_id}' or @ID='{target_id}' or @id='{target_id}']"
    c14n_target = c14n_xpath(signed_xml, f"({t_sel} | {t_sel}//@* | {t_sel}//node()[not(self::comment())] | {t_sel}//namespace::*)")

expected = base64.b64encode(hashlib.new(hash_alg, c14n_target).digest()).decode()
assert digest_b64 == expected, f"digest mismatch: {digest_b64} != {expected}\nc14n={c14n_target!r}"

with tempfile.TemporaryDirectory() as d:
    cert_p, pub_p, si_p, sig_p = f"{d}/c.der", f"{d}/pub.pem", f"{d}/si.bin", f"{d}/sig.bin"
    open(cert_p, "wb").write(cert_der)
    open(si_p, "wb").write(c14n_si)
    open(sig_p, "wb").write(sig_val)
    pub = subprocess.check_output(["openssl", "x509", "-inform", "DER", "-in", cert_p, "-pubkey", "-noout"])
    open(pub_p, "wb").write(pub)
    subprocess.check_call(["openssl", "dgst", f"-{hash_alg}", "-verify", pub_p, "-signature", sig_p, si_p])
"##;

#[tokio::test]
async fn enveloped_xmldsig_verified_independently_by_libxml2_c14n_and_openssl() {
    let pfx = generate_ecnpj_pfx("11222333000181", "XmlSign#2026");
    let loaded = open_test_pfx(pfx.pfx_bytes, "XmlSign#2026").await.expect("open");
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

#[tokio::test]
async fn xmldsig_inherits_root_namespaces_and_xml_lang_verified_by_libxml2() {
    let pfx = generate_ecnpj_pfx("11222333000181", "SpXml#2026");
    let loaded = open_test_pfx(pfx.pfx_bytes, "SpXml#2026").await.expect("open");
    let sp_batch = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<PedidoEnvioLoteRPS xmlns=\"http://www.prefeitura.sp.gov.br/nfe\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\">\
<Cabecalho Versao=\"1\"><CPFCNPJRemetente><CNPJ>11222333000181</CNPJ></CPFCNPJRemetente></Cabecalho>\
</PedidoEnvioLoteRPS>";
    let signed_root = sign_xml_enveloped(&loaded, sp_batch, "", XmlSignatureAlgorithm::RsaSha1).expect("sign sp");
    verify_xmldsig_independently(&signed_root, "", "sha1");

    // Both <Payload Id="p1"> AND <SignedInfo> must inherit ancestor xml:lang="pt-BR" and xmlns:xsi!
    let with_lang = "<Envelope xmlns=\"urn:env\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xml:lang=\"pt-BR\" xml:space=\"preserve\">\
<Payload Id=\"p1\"><Amount>100</Amount></Payload></Envelope>";
    let signed_lang =
        sign_xml_enveloped(&loaded, with_lang, "p1", XmlSignatureAlgorithm::RsaSha256).expect("sign lang");
    verify_xmldsig_independently(&signed_lang, "p1", "sha256");
}

#[tokio::test]
async fn c14n_handles_cr_tabs_cdata_comments_pi_xmlns_empty_and_sibling_signatures() {
    let pfx = generate_ecnpj_pfx("11222333000181", "Edge#2026");
    let loaded = open_test_pfx(pfx.pfx_bytes, "Edge#2026").await.expect("open");

    let edge_xml = "<Root xmlns=\"urn:r\"><Item Id=\"d1\" attr=\"a&#x9;b&#xA;c&#xD;\">\
<!-- comment dropped --><![CDATA[x & < y]]><?inroot arg?>\
<Unns xmlns=\"\">line1&#xD;\nline2</Unns></Item></Root>";
    let signed_child = sign_xml_enveloped(&loaded, edge_xml, "d1", XmlSignatureAlgorithm::RsaSha256).expect("sign d1");
    verify_xmldsig_independently(&signed_child, "d1", "sha256");

    // Root signing MUST succeed even though a sibling <Signature> for #d1 is already a direct child of <Root>!
    let signed_both =
        sign_xml_enveloped(&loaded, &signed_child, "", XmlSignatureAlgorithm::RsaSha256).expect("sign root");
    verify_xmldsig_independently(&signed_both, "d1", "sha256");
    verify_xmldsig_independently(&signed_both, "", "sha256");
    assert_eq!(
        sign_xml_enveloped(&loaded, &signed_both, "", XmlSignatureAlgorithm::RsaSha256).unwrap_err(),
        CertificateError::AlreadySigned
    );

    let same_uri = "<Root xmlns:a=\"urn:same\" xmlns:b=\"urn:same\"><a:Item b:k=\"1\" a:m=\"2\"/></Root>";
    let canon = c14n::canonicalize_element(same_uri, "", false).expect("c14n same uri");
    assert!(canon.contains("<a:Item b:k=\"1\" a:m=\"2\"></a:Item>"), "got: {canon}");
}

#[tokio::test]
async fn rejects_namespaced_and_duplicate_ids_without_leaking_values() {
    let pfx = generate_ecnpj_pfx("11222333000181", "Sec#2026");
    let loaded = open_test_pfx(pfx.pfx_bytes, "Sec#2026").await.expect("open");

    let ns_id = "<Root xmlns:x=\"urn:x\"><Child x:Id=\"DPS11222333000181\"/></Root>";
    let not_found =
        sign_xml_enveloped(&loaded, ns_id, "DPS11222333000181", XmlSignatureAlgorithm::RsaSha256).unwrap_err();
    assert_eq!(not_found, CertificateError::XmlElementNotFound);
    assert!(!not_found.to_string().contains("11222333000181"));

    let same_el_dup = "<Root><Child Id=\"DPS11222333000181\" id=\"DPS11222333000181\"/></Root>";
    let dup_err = sign_xml_enveloped(
        &loaded,
        same_el_dup,
        "DPS11222333000181",
        XmlSignatureAlgorithm::RsaSha256,
    )
    .unwrap_err();
    assert_eq!(dup_err, CertificateError::DuplicateXmlId);
    assert!(!dup_err.to_string().contains("11222333000181"));

    let two_el_dup = "<Root><A Id=\"DPS11222333000181\"/><B Id=\"DPS11222333000181\"/></Root>";
    assert_eq!(
        sign_xml_enveloped(
            &loaded,
            two_el_dup,
            "DPS11222333000181",
            XmlSignatureAlgorithm::RsaSha256
        )
        .unwrap_err(),
        CertificateError::DuplicateXmlId
    );
}

#[tokio::test]
async fn rejects_xml_id_conflict_doctype_and_root_double_signing() {
    let pfx = generate_ecnpj_pfx("11222333000181", "Sec#2026");
    let loaded = open_test_pfx(pfx.pfx_bytes, "Sec#2026").await.expect("open");

    let xml_id_conflict = "<Root><A Id=\"DPS11222333000181\"/><B xml:id=\"DPS11222333000181\"/></Root>";
    assert_eq!(
        sign_xml_enveloped(
            &loaded,
            xml_id_conflict,
            "DPS11222333000181",
            XmlSignatureAlgorithm::RsaSha256
        )
        .unwrap_err(),
        CertificateError::DuplicateXmlId
    );

    let doctype_xml = "<?xml version=\"1.0\"?><!DOCTYPE Root [<!ENTITY x \"1\">]><Root>&x;</Root>";
    assert!(matches!(
        sign_xml_enveloped(&loaded, doctype_xml, "", XmlSignatureAlgorithm::RsaSha256),
        Err(CertificateError::XmlParseFailed { .. })
    ));

    let root_with_id = "<Root Id=\"R1\"><Item>ok</Item></Root>";
    let signed_empty =
        sign_xml_enveloped(&loaded, root_with_id, "", XmlSignatureAlgorithm::RsaSha256).expect("sign ''");
    assert_eq!(
        sign_xml_enveloped(&loaded, &signed_empty, "R1", XmlSignatureAlgorithm::RsaSha256).unwrap_err(),
        CertificateError::AlreadySigned
    );
    let signed_by_id =
        sign_xml_enveloped(&loaded, root_with_id, "R1", XmlSignatureAlgorithm::RsaSha256).expect("sign #R1");
    assert_eq!(
        sign_xml_enveloped(&loaded, &signed_by_id, "", XmlSignatureAlgorithm::RsaSha256).unwrap_err(),
        CertificateError::AlreadySigned
    );
}

#[tokio::test]
async fn rejects_bad_id_malformed_xml_and_outside_pi_without_leaking_values() {
    let pfx = generate_ecnpj_pfx("11222333000181", "Sec#2026");
    let loaded = open_test_pfx(pfx.pfx_bytes, "Sec#2026").await.expect("open");

    let bad_id = sign_xml_enveloped(
        &loaded,
        "<Root/>",
        "bad\"11222333000181",
        XmlSignatureAlgorithm::RsaSha256,
    )
    .unwrap_err();
    assert_eq!(bad_id, CertificateError::InvalidXmlId);
    assert!(!bad_id.to_string().contains("11222333000181"));

    let parse_err = sign_xml_enveloped(
        &loaded,
        "<Root>11222333000181<unclosed>",
        "",
        XmlSignatureAlgorithm::RsaSha256,
    )
    .unwrap_err();
    assert!(matches!(parse_err, CertificateError::XmlParseFailed { .. }));
    assert!(!parse_err.to_string().contains("11222333000181"));

    let outside_pi = "<?xml version=\"1.0\"?><?outside pi?><Root/>";
    assert_eq!(
        sign_xml_enveloped(&loaded, outside_pi, "", XmlSignatureAlgorithm::RsaSha256).unwrap_err(),
        CertificateError::UnsupportedXmlStructure
    );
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
