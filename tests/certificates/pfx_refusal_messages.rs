//! What each caller of the PKCS#12 reader says about a file that has to be exported again (#455): the firm's
//! certificate screen, the lawyer's certificate dialog, and the automated filing with a stored certificate.

use app::models::Firm;
use app::services::court_filing::credentials::{SecretBytes, set_firm_a1_custody};
use app::services::court_filing::{IcpBrasilA1CertificateProvider, MniCertificateProvider};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use super::pfx_fixtures::{data_ci, der_seq, key_bag, pfx_of, pfx_with_pbes2_3des, wrap_pfx_raw_safe};
use super::pfx_selection::rsa_keys;
use crate::court_filing_automation::{multipart_a1_body, multipart_a1_inspect_body, setup_fixture};

const PIN: &str = "PinSigiloso#455";
const BOUNDARY: &str = "refused-pfx-boundary";

struct Refused {
    file: Vec<u8>,
    message: &'static str,
    filing_code: &'static str,
}

fn refused_files() -> [Refused; 3] {
    let [first, second] = rsa_keys().each_ref().map(|key| key_bag(&key.pkcs8));
    [
        Refused {
            file: pfx_of(&[data_ci(&[first.clone(), second])], PIN),
            message: "Este arquivo .pfx/.p12 tem mais de uma chave privada.",
            filing_code: "a1_several_private_keys",
        },
        Refused {
            file: wrap_pfx_raw_safe(&der_seq(&[data_ci(&[first])]), None),
            message: "Este arquivo .pfx/.p12 não tem a verificação de integridade por senha.",
            filing_code: "a1_missing_mac",
        },
        Refused {
            file: pfx_with_pbes2_3des(PIN),
            message: "Este arquivo .pfx/.p12 usa um formato de criptografia 3DES que não é aceito.",
            filing_code: "a1_pbes2_triple_des",
        },
    ]
}

fn assert_explains(response: &TestResponse, refused: &Refused) {
    response.assert_status(422);
    let body = response.text();
    let json: serde_json::Value = serde_json::from_str(&body).expect("json");
    let message = json["errors"]["pfx"][0].as_str().expect("message for the file field");
    assert!(message.starts_with(refused.message), "{message}");
    assert!(message.contains("xport") && message.contains("novamente"), "{message}");
    assert!(!body.contains(PIN));
}

async fn post_pfx(app: &Application, user: &app::models::User, path: &str, body: Vec<u8>) -> TestResponse {
    app.post(path)
        .acting_as(user)
        .header("accept", "application/json")
        .header("content-type", format!("multipart/form-data; boundary={BOUNDARY}"))
        .body(body)
        .await
}

#[laravel::test]
async fn the_firm_screen_and_the_lawyer_dialog_say_how_to_export_again(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let _: Firm = set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    for refused in refused_files() {
        let body = multipart_a1_body(BOUNDARY, "true", &refused.file, PIN, None);
        let firm_screen = post_pfx(&app, &fx.admin, "/erp/financeiro/faturamento/nfse/certificado", body).await;
        assert_explains(&firm_screen, &refused);

        let body = multipart_a1_inspect_body(BOUNDARY, &refused.file, PIN, "certificado.pfx");
        let dialog = post_pfx(&app, &fx.lawyer, "/erp/juridico/certificados/a1/inspecionar", body).await;
        assert_explains(&dialog, &refused);
    }
    Ok(())
}

#[laravel::test]
async fn a_stored_certificate_of_that_kind_stops_the_filing_with_its_own_code(
    _app: Application,
) -> laravel::Result<()> {
    for refused in refused_files() {
        let (pfx, pin) = (SecretBytes::new(refused.file), SecretBytes::from_string(PIN.to_owned()));
        let signed = IcpBrasilA1CertificateProvider
            .sign_documents(&pfx, &pin, &[b"%PDF-1.7"], "20261223120000")
            .await;
        assert_eq!(signed.unwrap_err(), refused.filing_code);
    }
    Ok(())
}
