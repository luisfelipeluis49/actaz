use app::models::FilingCredential;
use app::services::court_filing::credentials;
use app::services::court_filing::credentials::crypto::{unwrap_dek, wrap_dek_with_app_key};
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{
    AutoFilingFixture, TEST_A1_PIN, enroll_test_a1, enroll_test_cloud_a3, multipart_a1_body, multipart_a1_inspect_body,
    prepare_confirmed_package, setup_fixture, test_ecpf_pfx_bytes,
};

pub(super) const PREVIOUS_KEY: &str = "test-only-old-key-for-cert-vault";

pub(super) fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

#[laravel::test]
async fn two_gate_a1_opt_in_and_cloud_a3_without_firm_opt_in(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    assert_gate1_blocks_non_admin_and_pre_opt_in(&app, &fx).await?;
    enroll_cloud_a3_via_http(&app, &fx).await?;
    enable_firm_a1_opt_in(&app, &fx).await?;
    let wrapped = upload_a1_and_assert_db_ciphertext(&app, &fx).await?;
    assert_write_only_index_and_show_props(&app, &fx, &wrapped).await
}

async fn assert_gate1_blocks_non_admin_and_pre_opt_in(
    app: &Application,
    fx: &AutoFilingFixture,
) -> laravel::Result<()> {
    app.post("/erp/juridico/certificados/a1-opt-in")
        .acting_as(&fx.lawyer)
        .json(json!({ "enabled": true, "acknowledged": true }))
        .await
        .assert_status(403);

    let boundary = "a1-boundary-gate1";
    let body = multipart_a1_body(boundary, "true", test_ecpf_pfx_bytes(), TEST_A1_PIN, Some("deadbeef"));
    app.post("/erp/juridico/certificados/a1")
        .acting_as(&fx.lawyer)
        .header("accept", "application/json")
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(body)
        .await
        .assert_status(422);
    Ok(())
}

async fn enroll_cloud_a3_via_http(app: &Application, fx: &AutoFilingFixture) -> laravel::Result<()> {
    app.post("/erp/juridico/certificados/cloud-a3")
        .acting_as(&fx.lawyer)
        .json(json!({
            "provider": "vidaas",
            "label": "VIDaaS Pessoal",
            "subject_cn": "ADVOGADO CLOUD:123",
            "credential_ref": "vidaas-secret-token-777",
            "consent_accepted": true,
            "consent_version": "2026-12-v1",
        }))
        .await
        .assert_status(422);
    let count = FilingCredential::query()
        .filter(FilingCredential::firm_id.eq(fx.firm.id) & FilingCredential::kind.eq("cloud_a3"))
        .count()
        .await?;
    assert_eq!(count, 0, "disabled Cloud A3 enrollment must not store any row");
    Ok(())
}

async fn enable_firm_a1_opt_in(app: &Application, fx: &AutoFilingFixture) -> laravel::Result<()> {
    app.post("/erp/juridico/certificados/a1-opt-in")
        .acting_as(&fx.admin)
        .json(json!({ "enabled": true, "acknowledged": false }))
        .await
        .assert_status(422);
    app.post("/erp/juridico/certificados/a1-opt-in")
        .acting_as(&fx.admin)
        .json(json!({ "enabled": true, "acknowledged": true }))
        .await
        .assert_status(302);
    Ok(())
}

async fn upload_a1_and_assert_db_ciphertext(app: &Application, fx: &AutoFilingFixture) -> laravel::Result<String> {
    let boundary = "a1-boundary-consent";
    super::put_cpf_on_file(fx.firm.id, fx.lawyer.id, super::TEST_A1_CPF).await?;
    let secret_pfx = test_ecpf_pfx_bytes();
    let inspect_resp = app
        .post("/erp/juridico/certificados/a1/inspecionar")
        .acting_as(&fx.lawyer)
        .header("accept", "application/json")
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(multipart_a1_inspect_body(boundary, secret_pfx, TEST_A1_PIN, "cert.pfx"))
        .await;
    inspect_resp.assert_status(200);
    let inspected: serde_json::Value = serde_json::from_str(&inspect_resp.text()).expect("inspect json");
    let fp = inspected["fingerprint_sha256"].as_str().expect("fingerprint");

    for (consent, fingerprint, field) in [("false", Some(fp), "consent_accepted"), ("true", None, "pfx")] {
        app.post("/erp/juridico/certificados/a1")
            .acting_as(&fx.lawyer)
            .header("accept", "application/json")
            .header("content-type", format!("multipart/form-data; boundary={boundary}"))
            .body(multipart_a1_body(
                boundary,
                consent,
                secret_pfx,
                TEST_A1_PIN,
                fingerprint,
            ))
            .await
            .assert_invalid(&[field]);
    }

    let ok_body = multipart_a1_body(boundary, "true", secret_pfx, TEST_A1_PIN, Some(fp));
    app.post("/erp/juridico/certificados/a1")
        .acting_as(&fx.lawyer)
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(ok_body)
        .await
        .assert_status(302);
    assert_a1_db_ciphertext(fx.firm.id, secret_pfx, TEST_A1_PIN).await
}

async fn assert_a1_db_ciphertext(firm_id: i64, secret_pfx: &[u8], secret_pin: &str) -> laravel::Result<String> {
    let (wrapped, pfx_ct, pin_ct): (String, Vec<u8>, Vec<u8>) = db::query!(
        "SELECT wrapped_dek, pfx_ciphertext, pin_ciphertext
         FROM filing_credentials WHERE firm_id = {firm_id} AND kind = 'a1_pfx'
         ORDER BY id DESC LIMIT 1"
    )
    .select_as::<(String, Vec<u8>, Vec<u8>)>()
    .await?
    .into_iter()
    .next()
    .expect("a1 row");
    assert!(wrapped.starts_with("v1:"));
    assert!(!pfx_ct.windows(secret_pfx.len()).any(|w| w == secret_pfx));
    assert!(!pin_ct.windows(secret_pin.len()).any(|w| w == secret_pin.as_bytes()));
    Ok(wrapped)
}

async fn assert_write_only_index_and_show_props(
    app: &Application,
    fx: &AutoFilingFixture,
    wrapped: &str,
) -> laravel::Result<()> {
    let resp = app
        .get("/erp/juridico/certificados")
        .acting_as(&fx.lawyer)
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .await;
    resp.assert_status(200);
    let body = resp.text();
    assert!(!body.contains(TEST_A1_PIN));
    assert!(!body.contains(super::TEST_A1_CPF));
    assert!(!body.contains("vidaas-secret-token-777"));
    assert!(!body.contains(wrapped));

    let pkg = prepare_confirmed_package(fx, &fx.lawyer, "Pacote PJe Show").await?;
    let show = app
        .get(format!("/erp/juridico/peticionamento/{}", pkg.id))
        .acting_as(&fx.lawyer)
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .await;
    show.assert_status(200);
    let show_text = show.text();
    assert!(show_text.contains("\"bot_filing\""));
    assert!(show_text.contains("\"available_channels\":[]"));
    assert!(show_text.contains("\"cloud_a3_available\":false"));
    assert!(!show_text.contains("VIDaaS Pessoal"));
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn sealed_rotate_keys_rewraps_filing_credential_deks_and_cloud_refs(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let a3 = enroll_test_cloud_a3(firm.id, &fx.lawyer).await?;

    // Re-wrap A1 DEK and re-encrypt Cloud A3 ref under PREVIOUS_KEY to simulate pre-rotation data.
    let (dek, _) = unwrap_dek(firm.id, a1.id, fx.lawyer.id, a1.wrapped_dek.as_deref().unwrap())?;
    let prev_wrapped = wrap_dek_with_app_key(PREVIOUS_KEY.as_bytes(), firm.id, a1.id, fx.lawyer.id, &dek)?;
    let prev_enc = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let prev_cloud = prev_enc.encrypt_string("birdid-secret-ref-999")?;
    db::query!("UPDATE filing_credentials SET wrapped_dek = {prev_wrapped} WHERE id = {a1.id}")
        .update()
        .await?;
    db::query!("UPDATE filing_credentials SET cloud_credential_ref_encrypted = {prev_cloud} WHERE id = {a3.id}")
        .update()
        .await?;

    app.command("sealed:rotate-keys").await.assert_successful();
    assert_rotated_credentials(firm.id, fx.lawyer.id, a1.id, a3.id, &prev_wrapped).await
}

async fn assert_rotated_credentials(
    firm_id: i64,
    user_id: i64,
    a1_id: i64,
    a3_id: i64,
    prev_wrapped: &str,
) -> laravel::Result<()> {
    let a1_after = FilingCredential::find_or_fail(a1_id).await?;
    let a3_after = FilingCredential::find_or_fail(a3_id).await?;
    assert_ne!(a1_after.wrapped_dek.as_deref(), Some(prev_wrapped));
    let (_, still_prev) = unwrap_dek(firm_id, a1_id, user_id, a1_after.wrapped_dek.as_deref().unwrap())?;
    assert!(!still_prev);
    assert!(
        !a3_after
            .cloud_credential_ref_encrypted
            .as_ref()
            .unwrap()
            .uses_previous_key()
    );

    let (pfx, pin) = credentials::decrypt_a1_material(&a1_after)?;
    assert_eq!(pfx.as_slice(), test_ecpf_pfx_bytes());
    assert_eq!(pin.as_str().unwrap(), TEST_A1_PIN);
    assert_eq!(
        a3_after.cloud_credential_ref_encrypted.as_ref().unwrap().as_str(),
        "birdid-secret-ref-999"
    );
    Ok(())
}

#[laravel::test]
async fn cloud_a3_validation_failure_does_not_flash_credential_ref(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let secret_ref = "vidaas-top-secret-ref-never-flash";
    let resp = app
        .post("/erp/juridico/certificados/cloud-a3")
        .acting_as(&fx.lawyer)
        .from("/erp/juridico/certificados")
        .form([
            ("provider", "vidaas"),
            ("label", "VIDaaS Sem Consentimento"),
            ("subject_cn", "ADVOGADO TESTE:123"),
            ("credential_ref", secret_ref),
            ("consent_accepted", "false"),
            ("consent_version", "2026-12-v1"),
        ])
        .await;
    resp.assert_redirect_back_with_errors(&["provider"])
        .assert_session_missing_input("credential_ref");
    assert!(!resp.text().contains(secret_ref));
    Ok(())
}
