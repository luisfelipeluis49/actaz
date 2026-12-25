//! Group 1 (#457 part b): server-side A1 e-CPF inspection and enrollment guards.
//!
//! Proves holder, CPF (masked), issuer, serial, and validity are read strictly from the `.pfx`
//! before anything is stored, refuses e-CNPJ, expired, not-yet-valid, wrong password, corrupted
//! archive, oversized (> 64 KB) archive, member CPF mismatch, and swapped files, and never
//! leaks passwords, raw CPFs, or uploaded file names.

use app::models::domicilio::{DomicilioClient, DomicilioRepresentative};
use app::models::{Contact, FilingCredential};
use app::services::court_filing::credentials::{self, MAX_PFX_BYTES};
use laravel::model::create;
use laravel::testing::prelude::*;

use super::{AutoFilingFixture, multipart_a1_body, multipart_a1_inspect_body, put_cpf_on_file, setup_fixture};
use crate::common::certs::{TaxIdExt, TestCertSpec, generate_pfx};

const SECRET_PIN: &str = "PinSigiloso#9876";
const SECRET_FILENAME: &str = "meu_certificado_privado_ana_2026.pfx";
const VALID_CPF: &str = "52998224725";

#[laravel::test]
async fn a1_inspect_reads_ecpf_without_storing_and_enrolls_verified_metadata(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    put_cpf_on_file(fx.firm.id, fx.lawyer.id, VALID_CPF).await?;
    let pfx = gen_cert(
        "DRA ANA SOUZA:52998224725",
        Some(TaxIdExt::Cpf(VALID_CPF)),
        (2026, 1, 1),
        (2028, 12, 31),
        SECRET_PIN,
    );

    let fp = assert_inspect_returns_masked_summary(&app, &fx, &pfx.pfx_bytes).await?;
    let swap = post_enroll(
        &app,
        &fx.lawyer,
        &pfx.pfx_bytes,
        SECRET_PIN,
        Some("00".repeat(32).as_str()),
    )
    .await;
    swap.assert_status(422);
    assert_eq!(count_a1(fx.firm.id).await?, 0);

    let ok = post_enroll(&app, &fx.lawyer, &pfx.pfx_bytes, SECRET_PIN, Some(&fp)).await;
    ok.assert_status(302);
    let stored = FilingCredential::query()
        .filter(FilingCredential::firm_id.eq(fx.firm.id) & FilingCredential::kind.eq("a1_pfx"))
        .first()
        .await?
        .expect("stored a1");
    assert_eq!(stored.subject_cn, "DRA ANA SOUZA");
    assert!(stored.expires_at.is_some());
    assert!(stored.serial_number.is_some());
    Ok(())
}

async fn assert_inspect_returns_masked_summary(
    app: &Application,
    fx: &AutoFilingFixture,
    pfx_bytes: &[u8],
) -> laravel::Result<String> {
    let inspect_resp = post_inspect(app, &fx.lawyer, pfx_bytes, SECRET_PIN, SECRET_FILENAME).await;
    inspect_resp.assert_status(200);
    let body = inspect_resp.text();
    assert_no_secrets_leaked(&body, VALID_CPF);

    let json: serde_json::Value = serde_json::from_str(&body).expect("json");
    assert_eq!(json["holder_cn"], "DRA ANA SOUZA");
    assert_eq!(json["cpf_masked"], "***.***.***-25");
    let fp = json["fingerprint_sha256"].as_str().expect("fingerprint").to_string();
    assert_eq!(count_a1(fx.firm.id).await?, 0, "inspect must not store anything");
    Ok(fp)
}

#[laravel::test]
async fn a1_inspect_refuses_ecnpj_expired_future_wrong_pin_corrupt_oversized_and_cpf_mismatch(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    put_cpf_on_file(fx.firm.id, fx.lawyer.id, VALID_CPF).await?;

    assert_ecnpj_and_dates_refused(&app, &fx).await?;
    assert_wrong_pin_corrupt_and_oversized_refused(&app, &fx).await?;
    assert_profile_cpf_mismatch_refused(&app, &fx).await
}

async fn assert_ecnpj_and_dates_refused(app: &Application, fx: &AutoFilingFixture) -> laravel::Result<()> {
    let cnpj = gen_cert(
        "SOCIEDADE ADVOGADOS:11222333000181",
        Some(TaxIdExt::Cnpj("11222333000181")),
        (2026, 1, 1),
        (2028, 12, 31),
        SECRET_PIN,
    );
    let r1 = post_inspect(app, &fx.lawyer, &cnpj.pfx_bytes, SECRET_PIN, SECRET_FILENAME).await;
    r1.assert_status(422);
    assert!(r1.text().contains("e-CNPJ"));
    assert_no_secrets_leaked(&r1.text(), "11222333000181");

    let expired = gen_cert(
        "ADVOGADO EXPIRADO",
        Some(TaxIdExt::Cpf(VALID_CPF)),
        (2020, 1, 1),
        (2022, 12, 31),
        SECRET_PIN,
    );
    let r2 = post_inspect(app, &fx.lawyer, &expired.pfx_bytes, SECRET_PIN, SECRET_FILENAME).await;
    r2.assert_status(422);
    assert!(r2.text().contains("expirado"));

    let future = gen_cert(
        "ADVOGADO FUTURO",
        Some(TaxIdExt::Cpf(VALID_CPF)),
        (2028, 1, 1),
        (2030, 12, 31),
        SECRET_PIN,
    );
    let r3 = post_inspect(app, &fx.lawyer, &future.pfx_bytes, SECRET_PIN, SECRET_FILENAME).await;
    r3.assert_status(422);
    assert!(r3.text().contains("vigência"));
    Ok(())
}

async fn assert_wrong_pin_corrupt_and_oversized_refused(
    app: &Application,
    fx: &AutoFilingFixture,
) -> laravel::Result<()> {
    let valid = gen_cert(
        "ADVOGADO PIN",
        Some(TaxIdExt::Cpf(VALID_CPF)),
        (2026, 1, 1),
        (2028, 12, 31),
        SECRET_PIN,
    );
    let wrong_pin = "SenhaIncorreta#000";
    let r1 = post_inspect(app, &fx.lawyer, &valid.pfx_bytes, wrong_pin, SECRET_FILENAME).await;
    r1.assert_status(422);
    assert!(r1.text().contains("incorreta"));
    assert!(!r1.text().contains(wrong_pin));
    assert!(!r1.text().contains(SECRET_FILENAME));

    let r2 = post_inspect(
        app,
        &fx.lawyer,
        b"not-a-valid-pkcs12-archive",
        SECRET_PIN,
        SECRET_FILENAME,
    )
    .await;
    r2.assert_status(422);
    assert!(r2.text().contains(".pfx/.p12"));
    assert_no_secrets_leaked(&r2.text(), VALID_CPF);

    let big = vec![0x30u8; MAX_PFX_BYTES + 1];
    let r3 = post_inspect(app, &fx.lawyer, &big, SECRET_PIN, SECRET_FILENAME).await;
    r3.assert_status(422);
    assert!(r3.text().contains("64 KB"));
    Ok(())
}

async fn assert_profile_cpf_mismatch_refused(app: &Application, fx: &AutoFilingFixture) -> laravel::Result<()> {
    let profile_cpf = "11144477735";
    let contact = create!(Contact::factory() {
        firm_id: fx.firm.id,
        contact_type: "client",
        name: "Empresa Perfil CPF",
    })
    .await?;
    let client = create!(DomicilioClient {
        firm_id: fx.firm.id,
        contact_id: contact.id,
        cnpj: "11222333000181",
        legal_name: "Empresa Perfil CPF Ltda.",
        monitoring_enabled: false,
    })
    .await?;
    create!(DomicilioRepresentative {
        firm_id: fx.firm.id,
        domicilio_client_id: client.id,
        user_id: fx.lawyer.id,
        cpf: profile_cpf.to_string(),
        cpf_hint: "35",
    })
    .await?;

    let other_cpf_cert = gen_cert(
        "OUTRO ADVOGADO",
        Some(TaxIdExt::Cpf(VALID_CPF)),
        (2026, 1, 1),
        (2028, 12, 31),
        SECRET_PIN,
    );
    let resp = post_inspect(app, &fx.lawyer, &other_cpf_cert.pfx_bytes, SECRET_PIN, SECRET_FILENAME).await;
    resp.assert_status(422);
    let text = resp.text();
    assert!(text.contains("não corresponde ao CPF cadastrado"));
    assert_no_secrets_leaked(&text, VALID_CPF);
    assert!(!text.contains(profile_cpf));
    Ok(())
}

fn assert_no_secrets_leaked(text: &str, raw_tax_id: &str) {
    assert!(!text.contains(SECRET_PIN));
    assert!(!text.contains(SECRET_FILENAME));
    assert!(!text.contains(raw_tax_id));
}

async fn post_inspect(
    app: &Application,
    user: &app::models::User,
    pfx: &[u8],
    pin: &str,
    filename: &str,
) -> laravel::testing::TestResponse {
    let boundary = "a1-inspect-boundary";
    app.post("/erp/juridico/certificados/a1/inspecionar")
        .acting_as(user)
        .header("accept", "application/json")
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(multipart_a1_inspect_body(boundary, pfx, pin, filename))
        .await
}

async fn post_enroll(
    app: &Application,
    user: &app::models::User,
    pfx: &[u8],
    pin: &str,
    fingerprint: Option<&str>,
) -> laravel::testing::TestResponse {
    let boundary = "a1-enroll-boundary";
    app.post("/erp/juridico/certificados/a1")
        .acting_as(user)
        .header("accept", "application/json")
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(multipart_a1_body(boundary, "true", pfx, pin, fingerprint))
        .await
}

async fn count_a1(firm_id: i64) -> laravel::Result<u64> {
    FilingCredential::query()
        .filter(FilingCredential::firm_id.eq(firm_id) & FilingCredential::kind.eq("a1_pfx"))
        .count()
        .await
}

fn gen_cert(
    common_name: &str,
    tax_id_ext: Option<TaxIdExt<'_>>,
    not_before: (i32, u8, u8),
    not_after: (i32, u8, u8),
    password: &str,
) -> crate::common::certs::GeneratedPfx {
    generate_pfx(TestCertSpec {
        common_name,
        tax_id_ext,
        not_before,
        not_after,
        is_ca: false,
        digital_signature: true,
        legacy_pbes1: false,
        password,
    })
}
