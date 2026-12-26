//! Whose certificate may be stored (#457): the CPF of the member comes from an administrator, and without it
//! no certificate is even opened.

use app::models::{FilingCredential, FilingMemberCpf, Firm, FirmUser, User};
use app::services::court_filing::credentials;
use app::services::member_removal;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::{
    AutoFilingFixture, TEST_A1_CPF, TEST_A1_PIN, enroll_test_a1, multipart_a1_body, multipart_a1_inspect_body,
    put_cpf_on_file, setup_fixture, test_ecpf_pfx_bytes,
};
use crate::common::members::{add_member, member, seeded_profile};

const OWN_CPF: &str = "52998224725";
const OTHER_CPF: &str = "111.444.777-35";

async fn fixture_with_custody() -> laravel::Result<(AutoFilingFixture, Firm)> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    Ok((fx, firm))
}

async fn upload(app: &Application, user: &User, path: &str, body: Vec<u8>, boundary: &str) -> TestResponse {
    app.post(path)
        .acting_as(user)
        .header("accept", "application/json")
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(body)
        .await
}

async fn assert_both_steps_refuse(app: &Application, user: &User, expected: &str) {
    let boundary = "cpf-rule";
    let pfx = test_ecpf_pfx_bytes();
    let inspect = multipart_a1_inspect_body(boundary, pfx, TEST_A1_PIN, "cert.pfx");
    let store = multipart_a1_body(boundary, "true", pfx, TEST_A1_PIN, Some("00"));
    for (path, body) in [
        ("/erp/juridico/certificados/a1/inspecionar", inspect),
        ("/erp/juridico/certificados/a1", store),
    ] {
        let refused = upload(app, user, path, body, boundary).await;
        refused.assert_status(422);
        assert!(refused.text().contains(expected), "{}", refused.text());
        assert!(!refused.text().contains(TEST_A1_CPF));
    }
}

async fn record(app: &Application, actor: &User, member_id: i64, cpf: &str) -> TestResponse {
    app.post("/erp/juridico/certificados/cpf")
        .acting_as(actor)
        .header("accept", "application/json")
        .json(json!({ "user_id": member_id, "cpf": cpf }))
        .await
}

#[laravel::test]
async fn without_a_cpf_on_file_or_with_another_one_no_certificate_is_stored(app: Application) -> laravel::Result<()> {
    let (fx, firm) = fixture_with_custody().await?;
    assert_both_steps_refuse(&app, &fx.lawyer, "Peça a um administrador que o registre").await;

    put_cpf_on_file(firm.id, fx.lawyer.id, OWN_CPF).await?;
    assert_both_steps_refuse(&app, &fx.lawyer, "não corresponde ao CPF cadastrado").await;

    let stored = FilingCredential::query()
        .filter(FilingCredential::firm_id.eq(firm.id))
        .count()
        .await?;
    assert_eq!(stored, 0);
    Ok(())
}

#[laravel::test]
async fn only_an_administrator_records_the_cpf_of_an_active_member(app: Application) -> laravel::Result<()> {
    let (fx, firm) = fixture_with_custody().await?;
    record(&app, &fx.lawyer, fx.lawyer.id, OTHER_CPF)
        .await
        .assert_status(403);
    record(&app, &fx.admin, fx.lawyer.id, "111.444.777-00")
        .await
        .assert_invalid(&["cpf"]);

    let other_firm = create!(Firm::factory() {}).await?;
    let outsider = create!(User::factory() {}).await?;
    let profile = seeded_profile("Administrator").await?;
    add_member(&other_firm, &outsider, profile.id).await?;
    record(&app, &fx.admin, outsider.id, OTHER_CPF)
        .await
        .assert_invalid(&["user_id"]);
    assert!(FilingMemberCpf::for_member(firm.id, outsider.id).await?.is_none());

    record(&app, &fx.admin, fx.lawyer.id, OTHER_CPF)
        .await
        .assert_status(302);
    let recorded = FilingMemberCpf::for_member(firm.id, fx.lawyer.id).await?.expect("CPF");
    assert_eq!(
        (
            crate::common::encrypted::text(&recorded.cpf),
            recorded.cpf_hint.as_str()
        ),
        ("11144477735", "35")
    );
    assert_eq!(recorded.recorded_by_user_id, Some(fx.admin.id));
    Ok(())
}

async fn page_props(app: &Application, user: &User) -> laravel::Result<Value> {
    let page = app
        .get("/erp/juridico/certificados")
        .acting_as(user)
        .header("x-inertia", "true")
        .await;
    page.assert_ok();
    assert!(!page.text().contains(TEST_A1_CPF), "the CPF never reaches a page");
    let mut page: Value = serde_json::from_str(&page.text())?;
    Ok(page["props"].take())
}

#[laravel::test]
async fn the_list_of_cpfs_is_masked_and_only_for_administrators(app: Application) -> laravel::Result<()> {
    let (fx, firm) = fixture_with_custody().await?;
    put_cpf_on_file(firm.id, fx.lawyer.id, TEST_A1_CPF).await?;

    let lawyer = page_props(&app, &fx.lawyer).await?;
    assert_eq!(lawyer["own_cpf_on_file"], true);
    assert_eq!(lawyer["member_cpfs"], json!([]));

    let admin = page_props(&app, &fx.admin).await?;
    assert_eq!(admin["own_cpf_on_file"], false);
    let rows = admin["member_cpfs"].as_array().expect("rows");
    let row_of = |id: i64| rows.iter().find(|r| r["user_id"] == id).expect("member");
    assert_eq!(row_of(fx.lawyer.id)["cpf_masked"], "***.***.***-66");
    assert_eq!(row_of(fx.admin.id)["cpf_masked"], Value::Null);
    Ok(())
}

#[laravel::test]
async fn a_cpf_does_not_change_under_an_active_certificate(app: Application) -> laravel::Result<()> {
    let (fx, firm) = fixture_with_custody().await?;
    let a1 = enroll_test_a1(&firm, &fx.lawyer).await?;
    let refused = record(&app, &fx.admin, fx.lawyer.id, OTHER_CPF).await;
    refused.assert_invalid(&["cpf"]);
    assert!(refused.text().contains("Revogue o certificado"));

    credentials::revoke_and_purge(firm.id, a1.id, &fx.admin).await?;
    record(&app, &fx.admin, fx.lawyer.id, OTHER_CPF)
        .await
        .assert_status(302);
    Ok(())
}

#[laravel::test]
async fn the_cpf_leaves_with_the_member(_app: Application) -> laravel::Result<()> {
    let (_, firm) = fixture_with_custody().await?;
    let departing = create!(User::factory() {}).await?;
    let profile = seeded_profile("AutonomousLawyer").await?;
    add_member(&firm, &departing, profile.id).await?;
    put_cpf_on_file(firm.id, departing.id, OWN_CPF).await?;
    let membership = FirmUser::find_or_fail(member(firm.id, departing.id).await?).await?;
    member_removal::remove(membership.user_id, &membership, &Default::default()).await?;
    assert!(FilingMemberCpf::for_member(firm.id, departing.id).await?.is_none());
    Ok(())
}
