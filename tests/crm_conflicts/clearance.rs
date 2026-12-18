use app::models::{Firm, FirmUser, LegalCase, User};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::testing::prelude::*;
use laravel::{db, model::create};

use super::{JUSTIFICATION, client, opportunity, path, seeded, stage};

/// Asks for a conflict check of `party_name` on opportunity `id` and returns its snapshot.
async fn snapshot_for_party(app: &Application, admin: &User, id: i64, party_name: &str) -> String {
    let prepared = app
        .post(path(id, "partes-contrarias"))
        .acting_as(admin)
        .json(json!({"party_name": party_name}))
        .await;
    prepared.assert_ok();
    prepared.json()["report"]["snapshot"].as_str().unwrap().to_owned()
}

/// The stored justification is encrypted at rest and decrypts to the submitted text. Returns the row id.
async fn assert_evidence_encrypted(firm: &Firm, id: i64) -> laravel::Result<i64> {
    let row = db::query!(
        "SELECT id, justification FROM conflict_clearances WHERE firm_id = {firm.id} AND opportunity_id = {id}"
    )
    .select_as::<(i64, String)>()
    .await?
    .remove(0);
    assert_ne!(row.1, JUSTIFICATION);
    assert_eq!(laravel::crypt::decrypt_string(&row.1)?, JUSTIFICATION);
    Ok(row.0)
}

/// Updating, deleting or truncating clearance evidence is refused.
async fn assert_clearance_is_append_only() {
    for statement in [
        "UPDATE conflict_clearances SET justification = 'alterada'",
        "DELETE FROM conflict_clearances",
        "TRUNCATE conflict_clearances",
    ] {
        let error = db::transaction(async |tx| tx.query(statement).statement().await)
            .await
            .unwrap_err();
        assert!(format!("{error:?}").contains("Conflict clearance evidence is append-only"));
    }
}

#[laravel::test]
async fn clearance_evidence_is_encrypted_and_append_only(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded().await?;
    let (_, id) = opportunity(firm.id, "Solicitante da consulta").await?;
    client(firm.id, "Empresa Ipe").await?;
    let snapshot = snapshot_for_party(&app, &admin, id, "Empresa Ipê").await;
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&lawyer)
        .json(json!({"snapshot":snapshot,"justification": JUSTIFICATION}))
        .await
        .assert_forbidden();
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&admin)
        .json(json!({"snapshot":snapshot,"justification":"Muito curto"}))
        .await
        .assert_status(422);
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&admin)
        .json(json!({"snapshot":snapshot,"justification": JUSTIFICATION}))
        .await
        .assert_ok();

    let row_id = assert_evidence_encrypted(&firm, id).await?;
    assert_clearance_is_append_only().await;
    app.assert_database_has(
        "conflict_clearances",
        json!({"firm_id":firm.id,"opportunity_id":id,"id":row_id}),
    )
    .await;
    Ok(())
}

fn with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", "test-only-old-key-for-conflicts!")
        .create()
}

/// Inserts an opposing party and a clearance whose ciphertexts use the previous key.
async fn insert_previous_key_rows(
    firm: &Firm,
    id: i64,
    admin: &User,
    digits: &str,
    fingerprints: serde_json::Value,
) -> laravel::Result<()> {
    let old = Encrypter::new("test-only-old-key-for-conflicts!", Cipher::Aes256Cbc)?;
    let document = old.encrypt_string(digits)?;
    let justification = old.encrypt_string(JUSTIFICATION)?;
    db::query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key, document, document_index)
        VALUES ({firm.id}, {id}, 'Pessoa Adversa', 'pessoa adversa', {document}, repeat('a', 64))"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO conflict_clearances (firm_id, opportunity_id, actor_user_id, justification, fingerprints)
        VALUES ({firm.id}, {id}, {admin.id}, {justification}, {fingerprints})"
    )
    .insert()
    .await?;
    Ok(())
}

#[laravel::test(app = with_previous_key)]
async fn rotates_conflict_evidence_without_changing_audit_fingerprints(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let (_, id) = opportunity(firm.id, "Pessoa da consulta").await?;
    let digits = "52998224725";
    let fingerprints = json!(["historical-fingerprint"]);
    insert_previous_key_rows(&firm, id, &admin, digits, fingerprints.clone()).await?;

    app.command("sealed:rotate-keys").await.assert_successful();
    let (document, index) = db::query!(
        "SELECT document, document_index FROM opportunity_opposing_parties
        WHERE firm_id = {firm.id} AND opportunity_id = {id}"
    )
    .select_as::<(Encrypted<String>, String)>()
    .await?
    .remove(0);
    let row = db::query!(
        "SELECT justification, fingerprints FROM conflict_clearances
        WHERE firm_id = {firm.id} AND opportunity_id = {id}"
    )
    .select_one()
    .await?
    .unwrap();
    let justification: Encrypted<String> = row.try_get("justification")?;
    assert!(!document.uses_previous_key());
    assert!(!justification.uses_previous_key());
    assert_eq!(document.as_str(), digits);
    assert_eq!(justification.as_str(), JUSTIFICATION);
    assert_eq!(index, app::services::crm_conflicts::document_index(firm.id, digits)?);
    assert_eq!(row.try_get::<serde_json::Value>("fingerprints")?, fingerprints);
    Ok(())
}

/// Makes `lawyer` the responsible member of opportunity `id`.
async fn make_responsible(firm: &Firm, lawyer: &User, id: i64) -> laravel::Result<()> {
    let member = FirmUser::active_in_firm(lawyer.id, firm.id).await?.unwrap();
    db::query!("UPDATE opportunities SET responsible_member_id = {member.id} WHERE firm_id = {firm.id} AND id = {id}")
        .update()
        .await?;
    Ok(())
}

/// Two opposing-party cases with similar names; their titles and parties are protected. Returns their ids.
async fn create_protected_cases(firm_id: i64) -> laravel::Result<Vec<i64>> {
    let mut cases = Vec::new();
    for name in ["Companhia Marina", "Companhia Mariena"] {
        let mut case = create!(LegalCase::factory() { firm_id: firm_id }).await?;
        case.write_text(
            app::models::legal_case::CaseText {
                title: "Título protegido".into(),
                opposing_party: Some(name.into()),
                ..Default::default()
            },
            true,
        )
        .await?;
        cases.push(case.id);
    }
    Ok(cases)
}

/// The lawyer clears the visible hit only: the hidden one keeps the clearance blocked, so the win stays a 409.
async fn assert_partial_clearance_blocks_win(app: &Application, lawyer: &User, id: i64, snapshot: &str, won: i64) {
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(lawyer)
        .json(json!({"snapshot":snapshot,"justification":JUSTIFICATION}))
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.cleared", true)
        .assert_json_path("report.hits.1.cleared", false)
        .assert_json_path("report.can_clear", false)
        .assert_json_path("report.unresolved", true);
    app.patch(path(id, "etapa"))
        .acting_as(lawyer)
        .json(json!({"stage_id": won}))
        .await
        .assert_status(409);
}

/// Each protected case was opened in the conflict view by the admin, and never by the lawyer.
async fn assert_sealed_views(app: &Application, firm: &Firm, case_ids: &[i64], admin: &User, lawyer: &User) {
    for case_id in case_ids {
        app.assert_database_has(
            "sealed_case_views",
            json!({
                "firm_id":firm.id,"legal_case_id":case_id,"user_id":admin.id,"surface":"crm_conflicts"
            }),
        )
        .await;
        app.assert_database_missing(
            "sealed_case_views",
            json!({
                "firm_id":firm.id,"legal_case_id":case_id,"user_id":lawyer.id
            }),
        )
        .await;
    }
}

/// The first conflict check of the lawyer is audited with two hits, both unresolved.
async fn assert_conflict_check_logged(app: &Application, firm: &Firm, id: i64, lawyer: &User) {
    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id":firm.id,"subject_id":id,"user_id":lawyer.id,"action":"opportunity.conflict_checked",
            "metadata":{"hits":2,"unresolved":2}
        }),
    )
    .await;
}

#[laravel::test]
async fn responsible_lawyer_clears_only_visible_hits(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded().await?;
    let (_, id) = opportunity(firm.id, "Pessoa interessada").await?;
    client(firm.id, "Companhia Mariana").await?;
    make_responsible(&firm, &lawyer, id).await?;
    let cases = create_protected_cases(firm.id).await?;

    let saved = app
        .post(path(id, "partes-contrarias"))
        .acting_as(&lawyer)
        .json(json!({"party_name":"Companhia Mariana"}))
        .await;
    saved.assert_ok().assert_json_count_at("report.hits", 2);
    let snapshot = saved.json()["report"]["snapshot"].as_str().unwrap().to_owned();
    assert_conflict_check_logged(&app, &firm, id, &lawyer).await;

    let won = stage(firm.id, "won").await?;
    assert_partial_clearance_blocks_win(&app, &lawyer, id, &snapshot, won).await;

    let visible = app.post(path(id, "verificacoes-de-conflito")).acting_as(&admin).await;
    visible.assert_ok().assert_json_count_at("report.hits", 3);
    assert_sealed_views(&app, &firm, &cases, &admin, &lawyer).await;

    let snapshot = visible.json()["report"]["snapshot"].as_str().unwrap().to_owned();
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&admin)
        .json(json!({"snapshot":snapshot,"justification":JUSTIFICATION}))
        .await
        .assert_ok()
        .assert_json_path("report.unresolved", false);
    app.patch(path(id, "etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id": won}))
        .await
        .assert_redirect();
    Ok(())
}
