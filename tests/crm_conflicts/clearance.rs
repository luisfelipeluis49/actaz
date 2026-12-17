use app::models::{FirmUser, LegalCase};
use laravel::testing::prelude::*;
use laravel::{db, model::create};

use super::{JUSTIFICATION, client, opportunity, path, seeded, stage};

#[laravel::test]
async fn clearance_evidence_is_encrypted_and_append_only(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded().await?;
    let (_, id) = opportunity(firm.id, "Solicitante da consulta").await?;
    client(firm.id, "Empresa Ipe").await?;
    let prepared = app
        .post(path(id, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name":"Empresa Ipê"}))
        .await;
    prepared.assert_ok();
    let snapshot = prepared.json()["report"]["snapshot"].as_str().unwrap().to_owned();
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

    let row = db::query!(
        "SELECT id, justification FROM conflict_clearances WHERE firm_id = {firm.id} AND opportunity_id = {id}"
    )
    .select_as::<(i64, String)>()
    .await?
    .remove(0);
    assert_ne!(row.1, JUSTIFICATION);
    assert_eq!(laravel::crypt::decrypt_string(&row.1)?, JUSTIFICATION);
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
    app.assert_database_has(
        "conflict_clearances",
        json!({"firm_id":firm.id,"opportunity_id":id,"id":row.0}),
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

#[laravel::test(app = with_previous_key)]
async fn rotates_conflict_evidence_without_changing_audit_fingerprints(app: Application) -> laravel::Result<()> {
    use laravel::crypt::{Cipher, Encrypted, Encrypter};

    let (firm, admin, _, _) = seeded().await?;
    let (_, id) = opportunity(firm.id, "Pessoa da consulta").await?;
    let old = Encrypter::new("test-only-old-key-for-conflicts!", Cipher::Aes256Cbc)?;
    let digits = "52998224725";
    let document = old.encrypt_string(digits)?;
    let justification = old.encrypt_string(JUSTIFICATION)?;
    let fingerprints = json!(["historical-fingerprint"]);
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

#[laravel::test]
async fn responsible_lawyer_clears_only_visible_hits(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded().await?;
    let (_, id) = opportunity(firm.id, "Pessoa interessada").await?;
    client(firm.id, "Companhia Mariana").await?;
    let member = FirmUser::active_in_firm(lawyer.id, firm.id).await?.unwrap();
    db::query!("UPDATE opportunities SET responsible_member_id = {member.id} WHERE firm_id = {firm.id} AND id = {id}")
        .update()
        .await?;
    let mut cases = Vec::new();
    for name in ["Companhia Marina", "Companhia Mariena"] {
        let mut case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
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

    let saved = app
        .post(path(id, "partes-contrarias"))
        .acting_as(&lawyer)
        .json(json!({"party_name":"Companhia Mariana"}))
        .await;
    saved.assert_ok().assert_json_count_at("report.hits", 2);
    let snapshot = saved.json()["report"]["snapshot"].as_str().unwrap().to_owned();
    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id":firm.id,"subject_id":id,"user_id":lawyer.id,"action":"opportunity.conflict_checked",
            "metadata":{"hits":2,"unresolved":2}
        }),
    )
    .await;

    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&lawyer)
        .json(json!({"snapshot":snapshot,"justification":JUSTIFICATION}))
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.cleared", true)
        .assert_json_path("report.hits.1.cleared", false)
        .assert_json_path("report.can_clear", false)
        .assert_json_path("report.unresolved", true);
    let stage = stage(firm.id, "won").await?;
    app.patch(path(id, "etapa"))
        .acting_as(&lawyer)
        .json(json!({"stage_id": stage}))
        .await
        .assert_status(409);

    let visible = app.post(path(id, "verificacoes-de-conflito")).acting_as(&admin).await;
    visible.assert_ok().assert_json_count_at("report.hits", 3);
    for case_id in cases {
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
    let snapshot = visible.json()["report"]["snapshot"].as_str().unwrap().to_owned();
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&admin)
        .json(json!({"snapshot":snapshot,"justification":JUSTIFICATION}))
        .await
        .assert_ok()
        .assert_json_path("report.unresolved", false);
    app.patch(path(id, "etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id": stage}))
        .await
        .assert_redirect();
    Ok(())
}
