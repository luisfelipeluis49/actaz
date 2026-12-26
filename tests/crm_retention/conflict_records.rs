use app::models::{Firm, LegalCase, User};
use app::services::crm_retention::sweep_firm;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use laravel::{db::query, model::create};

use super::{
    OLD_KEY, assert_activity, contact, eligible_closed_client, erasure_path, firm_member, member, previous_key_app,
    seed,
};

/// CED arts. 19–21 and CC art. 132 §3º: a later case-entry date cannot block the anonymization sweep.
#[laravel::test]
async fn engagement_years_include_the_closure_and_are_capped_at_it(_: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let (client_id, _) = contact(firm_id, "won").await?;
    query!("UPDATE contacts SET contract_mandate_ended_on='2020-03-15' WHERE firm_id={firm_id} AND id={client_id}")
        .update()
        .await?;
    let case_id = create!(LegalCase::factory() { firm_id: firm_id, contact_id: Some(client_id) })
        .await?
        .id;
    query!(
        "UPDATE legal_cases SET status = 'closed', closed_on = '2020-03-15', created_at = '2026-04-01 12:00'
         WHERE firm_id = {firm_id} AND id = {case_id}"
    )
    .update()
    .await?;

    assert_eq!(sweep_firm(firm_id, date(2025, 3, 15)).await?, 1);
    let years = query!(
        "SELECT engagement_start_year, engagement_end_year FROM crm_conflict_records
         WHERE firm_id = {firm_id} AND kind = 'ex_cliente'"
    )
    .select_one_as::<(i32, i32)>()
    .await?
    .unwrap();
    assert_eq!(years, (2020, 2020));
    assert_activity(firm_id, client_id, "crm.contact.anonymized", "client_closed", true).await?;
    Ok(())
}

#[laravel::test]
async fn conflict_record_kind_requires_the_matching_purge_date(app: Application) -> laravel::Result<()> {
    seed().await?;
    query!(
        r#"DO $$ BEGIN
             BEGIN
               INSERT INTO crm_conflict_records
                   (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on, kind)
               VALUES ((SELECT min(id) FROM firms), 'test-name', '[]', 'test-names', CURRENT_DATE, CURRENT_DATE, NULL, 'ex_lead');
               RAISE EXCEPTION 'expected ex_lead NULL purge_on to be rejected';
             EXCEPTION WHEN check_violation THEN NULL;
             END;
             BEGIN
               INSERT INTO crm_conflict_records
                   (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on, kind)
               VALUES ((SELECT min(id) FROM firms), 'test-name', '[]', 'test-names', CURRENT_DATE, CURRENT_DATE,
                       CURRENT_DATE + 1, 'ex_cliente');
               RAISE EXCEPTION 'expected ex_cliente non-NULL purge_on to be rejected';
             EXCEPTION WHEN check_violation THEN NULL;
             END;
           END $$"#
    )
    .statement()
    .await?;
    app.assert_database_missing("crm_conflict_records", json!({"kind": "ex_lead"}))
        .await;
    app.assert_database_missing("crm_conflict_records", json!({"kind": "ex_cliente"}))
        .await;
    Ok(())
}

/// LGPD arts. 7º VI, 16 I and 18 VI and CED arts. 19–21: enforce confidentiality and tenant boundaries.
#[laravel::test]
async fn erasure_and_conflict_records_are_role_and_tenant_scoped(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let other = create!(Firm::factory() {}).await?.id;
    let (id, _) = contact(firm_id, "open").await?;
    let (foreign, _) = contact(other, "open").await?;
    let admin = member("admin").await?;
    let lawyer = member("autonomo").await?;
    let record = seed_conflict_records(firm_id, other).await?;
    for role in ["colaborador", "supervisionado"] {
        app.post(erasure_path(id))
            .acting_as(&member(role).await?)
            .await
            .assert_forbidden();
    }
    assert_record_listing_is_admin_only(&app, &admin, &lawyer).await;
    app.get(format!("/erp/crm/registros-de-conflito/{record}"))
        .acting_as(&admin)
        .await
        .assert_not_found();
    app.post(erasure_path(foreign))
        .acting_as(&admin)
        .await
        .assert_not_found();
    app.post(erasure_path(id))
        .acting_as(&lawyer)
        .await
        .assert_redirect_to("/erp/crm/contacts");
    Ok(())
}

/// Seeds one lead record and one ex-client record in the firm, and one lead record in the other firm (returned).
async fn seed_conflict_records(firm_id: i64, other: i64) -> laravel::Result<i64> {
    create_record(
        firm_id,
        &laravel::crypt::encrypt_string("Lead arquivado")?,
        &laravel::crypt::encrypt_string("[]")?,
    )
    .await?;
    let client_name = laravel::crypt::encrypt_string("Cliente arquivado")?;
    let empty_opponents = laravel::crypt::encrypt_string("[]")?;
    query!(
        "INSERT INTO crm_conflict_records
         (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on, kind)
         VALUES ({firm_id}, {client_name}, '[]', {empty_opponents}, '2027-03-15', '2032-09-15', NULL, 'ex_cliente')"
    )
    .insert()
    .await?;
    create_record(
        other,
        &laravel::crypt::encrypt_string("Nome")?,
        &laravel::crypt::encrypt_string("[]")?,
    )
    .await
}

async fn assert_record_listing_is_admin_only(app: &Application, admin: &User, lawyer: &User) {
    app.get("/erp/crm/registros-de-conflito")
        .acting_as(lawyer)
        .await
        .assert_forbidden();
    app.get("/erp/crm/registros-de-conflito")
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/ConflictRecords")
        .has_count("records", 2)
        .satisfies("records", |rows: Vec<serde_json::Value>| {
            let kinds: Vec<_> = rows.iter().filter_map(|row| row["kind"].as_str()).collect();
            kinds.contains(&"ex_lead") && kinds.contains(&"ex_cliente")
        });
}

/// CED arts. 19–21: former-client records are screened only inside their firm.
#[laravel::test]
async fn former_client_conflict_screening_is_firm_scoped(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let other = create!(Firm::factory() {}).await?.id;
    let admin = member("admin").await?;
    let (contact_id, opportunity_id) = contact(firm_id, "open").await?;
    let name = laravel::crypt::encrypt_string("Cliente Confidencial")?;
    let opponents = laravel::crypt::encrypt_string("[]")?;
    query!(
        "INSERT INTO crm_conflict_records
         (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on, kind)
         VALUES ({other}, {name}, '[]', {opponents}, '2027-03-15', '2027-09-15', NULL, 'ex_cliente')"
    )
    .insert()
    .await?;
    query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key)
         VALUES ({firm_id}, {opportunity_id}, 'Cliente Confidencial', 'cliente confidencial')"
    )
    .insert()
    .await?;
    app.assert_database_has("contacts", json!({"firm_id": firm_id, "id": contact_id}))
        .await;
    app.post(format!(
        "/erp/crm/funil/oportunidades/{opportunity_id}/verificacoes-de-conflito"
    ))
    .acting_as(&admin)
    .await
    .assert_ok()
    .assert_json_path("report.hits", json!([]));
    Ok(())
}

async fn create_record(firm_id: i64, name: &str, opponents: &str) -> laravel::Result<i64> {
    Ok(query!(
        "INSERT INTO crm_conflict_records
         (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on)
         VALUES ({firm_id}, {name}, '[]', {opponents}, '2027-03-15', '2027-09-15', '2032-09-15') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

/// LGPD arts. 16 I and 18 VI: ordinary deletion must still reject append-only evidence.
#[laravel::test]
async fn plain_deletes_preserve_evidence(_: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    assert!(
        query!("DELETE FROM contact_consents WHERE firm_id = {firm_id}")
            .delete()
            .await
            .is_err()
    );
    assert!(
        query!("DELETE FROM contact_interactions WHERE firm_id = {firm_id}")
            .delete()
            .await
            .is_err()
    );
    assert!(
        query!("DELETE FROM conflict_clearances WHERE firm_id = {firm_id}")
            .delete()
            .await
            .is_err()
    );
    let record = create_record(
        firm_id,
        &laravel::crypt::encrypt_string("Nome")?,
        &laravel::crypt::encrypt_string("[]")?,
    )
    .await?;
    assert!(
        query!("DELETE FROM crm_conflict_records WHERE firm_id = {firm_id} AND id = {record}")
            .delete()
            .await
            .is_err()
    );
    Ok(())
}

/// LGPD arts. 7º II and 16 I and CED arts. 19–21 and 35–36: preserve ex-client names through key rotation.
#[laravel::test(app = previous_key_app)]
async fn rotates_ex_client_conflict_secrets_and_indexes(app: Application) -> laravel::Result<()> {
    use laravel::crypt::Encrypted;

    let firm_id = seed().await?;
    let subject_digits = "52998224725";
    let opponent_digits = "12345678000195";
    let id = seed_old_key_ex_client(firm_id, subject_digits, opponent_digits).await?;
    app.command("sealed:rotate-keys").await.assert_successful();
    let (subject, opponents, document, subject_index, parties) = query!(
        "SELECT subject_name, opposing_party_names, subject_document, subject_document_index, opposing_parties
         FROM crm_conflict_records
         WHERE firm_id = {firm_id} AND id = {id} AND kind = 'ex_cliente' AND purge_on IS NULL"
    )
    .select_one_as::<(
        Encrypted<String>,
        Encrypted<String>,
        Encrypted<String>,
        String,
        serde_json::Value,
    )>()
    .await?
    .unwrap();
    assert_eq!(subject.as_str(), "Nome");
    assert_eq!(opponents.as_str(), "[\"Outra pessoa\"]");
    assert!(!subject.uses_previous_key() && !opponents.uses_previous_key());
    assert_eq!(document.as_str(), subject_digits);
    assert_eq!(
        subject_index,
        app::services::crm_conflicts::document_index(firm_id, subject_digits)?
    );
    assert_rotated_party(firm_id, &parties[0], opponent_digits)?;
    Ok(())
}

fn assert_rotated_party(firm_id: i64, party: &serde_json::Value, opponent_digits: &str) -> laravel::Result<()> {
    assert_eq!(
        laravel::crypt::decrypt_string(party["document"].as_str().unwrap())?,
        opponent_digits
    );
    assert_eq!(
        party["document_index"].as_str(),
        Some(app::services::crm_conflicts::document_index(firm_id, opponent_digits)?.as_str())
    );
    Ok(())
}

async fn seed_old_key_ex_client(firm_id: i64, subject_digits: &str, opponent_digits: &str) -> laravel::Result<i64> {
    use laravel::crypt::{Cipher, Encrypter};

    let old = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?;
    let subject_name = old.encrypt_string("Nome")?;
    let subject_document = old.encrypt_string(subject_digits)?;
    let opponents = old.encrypt_string("[\"Outra pessoa\"]")?;
    let party_document = old.encrypt_string(opponent_digits)?;
    let parties = json!([{
        "name_key": "outra pessoa",
        "document": party_document,
        "document_index": "old-opponent-index"
    }]);
    Ok(query!(
        "INSERT INTO crm_conflict_records
         (firm_id, subject_name, subject_document, subject_document_index, opposing_parties, opposing_party_names,
          triage_date, erased_on, purge_on, kind)
         VALUES ({firm_id}, {subject_name}, {subject_document}, 'old-subject-index', {parties}, {opponents},
                 '2027-03-15', '2032-09-15', NULL, 'ex_cliente')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

/// The reason of a clearance may name the client (#519).
#[laravel::test]
async fn erasure_takes_the_reasons_given_for_the_cases_of_the_client(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let actor = member("admin").await?;
    let (_, case_id) = eligible_closed_client(firm_id).await?;
    let reason = laravel::crypt::encrypt_string("O cliente e a parte contrária são pessoas diferentes.")?;
    query!(
        "INSERT INTO conflict_clearances (firm_id, legal_case_id, actor_user_id, fingerprints, justification)
         VALUES ({firm_id}, {case_id}, {actor.id}, '[\"x\"]', {reason})"
    )
    .insert()
    .await?;
    query!("UPDATE legal_cases SET conflict_status = 'released' WHERE id = {case_id}")
        .update()
        .await?;
    assert_eq!(sweep_firm(firm_id, date(2040, 1, 1)).await?, 1);
    app.assert_database_missing("conflict_clearances", json!({"legal_case_id": case_id}))
        .await;
    let status = query!("SELECT conflict_status FROM legal_cases WHERE id = {case_id}")
        .scalar::<Option<String>>()
        .await?;
    assert_eq!(status.flatten(), None, "without its reason the case is not checked");
    Ok(())
}

/// The number of a client is in `finance_contact_documents`. It stays with the record, so the ex-client is found under
/// another name; a number that cannot be decrypted does not stop the erasure.
#[laravel::test]
async fn the_record_of_an_ex_client_keeps_the_registered_document(_: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let editor = firm_member(firm_id, member("admin").await?.id).await?;
    let cpf = laravel::crypt::encrypt_string("52998224725")?;
    for value in [cpf.as_str(), "not a ciphertext"] {
        let (id, _) = eligible_closed_client(firm_id).await?;
        query!(
            "INSERT INTO finance_contact_documents (firm_id, contact_id, document_kind, document_encrypted, updated_by)
             VALUES ({firm_id}, {id}, 'cpf', {value}, {editor})"
        )
        .insert()
        .await?;
        assert_eq!(sweep_firm(firm_id, date(2040, 1, 1)).await?, 1);
    }
    let kept = query!("SELECT subject_document_index FROM crm_conflict_records WHERE firm_id = {firm_id} ORDER BY id")
        .select_as::<(Option<String>,)>()
        .await?;
    let index = app::services::crm_conflicts::document_index(firm_id, "52998224725")?;
    assert_eq!(kept, [(Some(index),), (None,)]);
    Ok(())
}

/// The conflict check goes on finding the other side by its name, and by the index of the number, when no key opens the
/// number itself (#519).
#[laravel::test]
async fn an_unreadable_number_of_the_other_side_does_not_stop_the_deletion(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = member("admin").await?;
    let (id, opportunity) = contact(firm_id, "lost").await?;
    let number = crate::common::encrypted::lost()?;
    query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key, document, document_index)
         VALUES ({firm_id}, {opportunity}, 'Parte de Teste', 'parte de teste', {number}, repeat('a', 64))"
    )
    .insert()
    .await?;

    assert_eq!(sweep_firm(firm_id, date(2032, 3, 16)).await?, 1);

    let kept = query!("SELECT count(*) FROM crm_conflict_records WHERE firm_id = {firm_id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(kept, Some(1));
    let index =
        query!("SELECT opposing_parties->0->>'document_index' FROM crm_conflict_records WHERE firm_id = {firm_id}")
            .scalar::<String>()
            .await?;
    assert_eq!(index, Some("a".repeat(64)), "the number goes on answering the checks");
    let page = app.get("/erp/crm/registros-de-conflito").acting_as(&admin).await;
    page.assert_ok();
    assert!(page.text().contains("Parte de Teste"), "client {id}");
    Ok(())
}
