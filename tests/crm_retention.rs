use app::models::{Contact, Firm, LegalCase, User};
use app::services::crm_retention::{request_erasure, sweep_firm};
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use laravel::{db::query, model::create};

async fn seed(app: &Application) -> laravel::Result<i64> {
    app.seed(app::seeders::database).await;
    Ok(Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?
        .id)
}

async fn member(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn contact(firm_id: i64, status: &str) -> laravel::Result<(i64, i64)> {
    let id = create!(Contact::factory() { firm_id: firm_id, name: "Pessoa de Teste" })
        .await?
        .id;
    query!("UPDATE contacts SET created_at = '2027-03-15 12:00' WHERE firm_id = {firm_id} AND id = {id}")
        .update()
        .await?;
    let opportunity = query!(
        "INSERT INTO opportunities (firm_id, contact_id, title, stage_id, status, created_at, lost_at, won_at, loss_reason)
         SELECT {firm_id}, {id}, 'Atendimento inicial', id, kind, '2027-03-15 12:00+00',
                CASE WHEN kind = 'lost' THEN TIMESTAMPTZ '2027-03-15 12:00+00' END,
                CASE WHEN kind = 'won' THEN TIMESTAMPTZ '2027-03-15 12:00+00' END,
                CASE WHEN kind = 'lost' THEN 'preco' END
         FROM funnel_stages WHERE firm_id = {firm_id} AND kind = {status} ORDER BY position LIMIT 1 RETURNING id"
    ).scalar::<i64>().await?.unwrap();
    Ok((id, opportunity))
}

fn erasure_path(id: i64) -> String {
    format!("/erp/crm/contatos/{id}/eliminacao")
}

/// LGPD arts. 15 I, 16 I and IV and CC art. 132 §3º: erase on the six-month date with aggregate upserts.
#[laravel::test]
async fn due_leads_roll_up_by_outcome_and_firm(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let other = create!(Firm::factory() {}).await?.id;
    let (lost, _) = contact(firm_id, "lost").await?;
    let (open, _) = contact(firm_id, "open").await?;
    let (other_id, _) = contact(other, "open").await?;
    assert_eq!(sweep_firm(firm_id, date(2027, 9, 14)).await?, 0);
    assert_eq!(sweep_firm(firm_id, date(2027, 9, 15)).await?, 2);
    let (again, _) = contact(firm_id, "open").await?;
    assert_eq!(sweep_firm(firm_id, date(2027, 9, 15)).await?, 1);
    assert_eq!(sweep_firm(firm_id, date(2027, 9, 15)).await?, 0);
    for id in [lost, open, again] {
        app.assert_database_missing("contacts", json!({"id": id, "firm_id": firm_id}))
            .await;
    }
    app.assert_database_has("contacts", json!({"id": other_id, "firm_id": other}))
        .await;
    app.assert_database_has("crm_funnel_aggregates", json!({
        "firm_id": firm_id, "period_month": "2027-03-01", "outcome": "lost", "loss_reason": "sem_retorno", "count": 2
    })).await;
    app.assert_database_has(
        "crm_funnel_aggregates",
        json!({
            "firm_id": firm_id, "outcome": "lost", "loss_reason": "preco", "count": 1
        }),
    )
    .await;
    app.assert_database_missing("crm_funnel_aggregates", json!({"firm_id": other}))
        .await;
    let metadata = query!(
        "SELECT metadata FROM activity_log WHERE firm_id = {firm_id} AND subject_id = {open}
                           AND action = 'crm.contact.erased'"
    )
    .scalar::<serde_json::Value>()
    .await?;
    assert_eq!(
        metadata,
        Some(json!({"basis": "no_reply", "conflict_record_kept": false}))
    );
    Ok(())
}

/// LGPD art. 18 VI, arts. 7º VI and 16 I, and CED arts. 19–21: keep only the minimum conflict record.
#[laravel::test]
async fn erasure_retains_conflict_evidence_and_purges_on_due_date(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let actor = member("admin").await?;
    let (id, opportunity) = contact(firm_id, "open").await?;
    let (no_evidence, _) = contact(firm_id, "open").await?;
    assert!(request_erasure(firm_id, no_evidence, actor.id).await?);
    app.assert_database_missing("crm_conflict_records", json!({"firm_id": firm_id}))
        .await;
    let (issued, issued_opportunity) = contact(firm_id, "open").await?;
    let ciphertext = laravel::crypt::encrypt_string("{}")?;
    query!(
        "INSERT INTO proposals (firm_id, opportunity_id, created_by, status, terms, issuance, sent_on, valid_until)
         VALUES ({firm_id}, {issued_opportunity}, {actor.id}, 'sent', {ciphertext}, {ciphertext}, '2027-03-15', '2027-04-15')"
    ).insert().await?;
    assert!(
        query!("DELETE FROM proposals WHERE firm_id = {firm_id} AND opportunity_id = {issued_opportunity}")
            .delete()
            .await
            .is_err()
    );
    assert!(request_erasure(firm_id, issued, actor.id).await?);
    app.assert_database_missing(
        "proposals",
        json!({"firm_id": firm_id, "opportunity_id": issued_opportunity}),
    )
    .await;
    query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key)
         VALUES ({firm_id}, {opportunity}, 'Parte de Teste', 'parte de teste')"
    )
    .insert()
    .await?;
    app.post(erasure_path(id))
        .acting_as(&actor)
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let metadata = query!(
        "SELECT metadata FROM activity_log WHERE firm_id = {firm_id} AND subject_id = {id}
                           AND action = 'crm.contact.erased'"
    )
    .scalar::<serde_json::Value>()
    .await?;
    assert_eq!(
        metadata,
        Some(json!({"basis": "erasure_request", "conflict_record_kept": true}))
    );

    let (_, screening) = contact(firm_id, "open").await?;
    app.post(format!("/erp/crm/funil/oportunidades/{screening}/partes-contrarias"))
        .acting_as(&actor)
        .json(json!({"party_name":"Pessoa de Teste"}))
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.source", "former_lead_record");
    let (new_subject, screening) = contact(firm_id, "open").await?;
    query!("UPDATE contacts SET name = 'Parte de Teste' WHERE firm_id = {firm_id} AND id = {new_subject}")
        .update()
        .await?;
    app.post(format!(
        "/erp/crm/funil/oportunidades/{screening}/verificacoes-de-conflito"
    ))
    .acting_as(&actor)
    .await
    .assert_ok()
    .assert_json_path("report.hits.0.source", "former_lead_record")
    .assert_json_path("report.hits.0.name", "");
    let purge = app::support::civil_periods::add_years_cc132(app::services::retention::today()?, 5);
    sweep_firm(firm_id, purge.yesterday()?).await?;
    let count = query!("SELECT count(*) FROM crm_conflict_records WHERE firm_id = {firm_id} AND purge_on = {purge}")
        .scalar::<i64>()
        .await?;
    assert_eq!(count, Some(2));
    sweep_firm(firm_id, purge).await?;
    app.assert_database_missing("crm_conflict_records", json!({"firm_id": firm_id, "purge_on": purge}))
        .await;
    Ok(())
}

/// EOAB arts. 25 and 25-A, CC arts. 132 §3º and 206 §5º II and LGPD arts. 7º VI, 15 I and 16 I.
#[laravel::test]
async fn client_requires_closed_cases_and_is_anonymized_on_due_date(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let admin = member("admin").await?;
    let (id, _) = contact(firm_id, "won").await?;
    app.post(erasure_path(id))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_json_path(
            "errors.erasure.0",
            "Os dados são mantidos até o fim do prazo de retenção, conforme os arts. 7º, VI, e 16, I, da LGPD.",
        );

    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm_id, "subject_id": id, "action": "crm.contact.erasure_refused"}),
    )
    .await;
    assert_eq!(sweep_firm(firm_id, date(2032, 5, 20)).await?, 0);
    let case_id = create!(LegalCase::factory() { firm_id: firm_id, contact_id: Some(id) })
        .await?
        .id;
    assert_eq!(sweep_firm(firm_id, date(2032, 5, 20)).await?, 0);
    query!(
        "UPDATE legal_cases SET status = 'closed', closed_on = '2027-05-20'
            WHERE firm_id = {firm_id} AND id = {case_id}"
    )
    .update()
    .await?;
    assert_eq!(sweep_firm(firm_id, date(2032, 5, 19)).await?, 0);
    assert_eq!(sweep_firm(firm_id, date(2032, 5, 20)).await?, 1);
    app.assert_database_has(
        "contacts",
        json!({"firm_id": firm_id, "id": id, "name": "Cliente anonimizado", "email": null}),
    )
    .await;
    app.assert_database_has(
        "legal_cases",
        json!({"firm_id": firm_id, "id": case_id, "contact_id": id, "status": "closed"}),
    )
    .await;
    app.assert_database_missing("opportunities", json!({"firm_id": firm_id, "contact_id": id}))
        .await;
    app.assert_database_missing("crm_conflict_records", json!({"firm_id": firm_id}))
        .await;
    Ok(())
}

/// LGPD arts. 7º VI, 16 I and 18 VI and CED arts. 19–21: enforce confidentiality and tenant boundaries.
#[laravel::test]
async fn erasure_and_conflict_records_are_role_and_tenant_scoped(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let other = create!(Firm::factory() {}).await?.id;
    let (id, _) = contact(firm_id, "open").await?;
    let (foreign, _) = contact(other, "open").await?;
    let admin = member("admin").await?;
    let lawyer = member("autonomo").await?;
    let record = create_record(
        other,
        &laravel::crypt::encrypt_string("Nome")?,
        &laravel::crypt::encrypt_string("[]")?,
    )
    .await?;
    for role in ["colaborador", "supervisionado"] {
        app.post(erasure_path(id))
            .acting_as(&member(role).await?)
            .await
            .assert_forbidden();
    }
    app.get("/erp/crm/registros-de-conflito")
        .acting_as(&lawyer)
        .await
        .assert_forbidden();
    app.get("/erp/crm/registros-de-conflito")
        .acting_as(&admin)
        .await
        .assert_ok();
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
async fn plain_deletes_preserve_evidence(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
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

const OLD_KEY: &str = "test-only-old-key-for-conflicts!";

fn previous_key_app() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

/// LGPD arts. 7º VI and 16 I and CED arts. 19–21: preserve encrypted names through key rotation.
#[laravel::test(app = previous_key_app)]
async fn rotates_both_conflict_record_names(app: Application) -> laravel::Result<()> {
    use laravel::crypt::{Cipher, Encrypted, Encrypter};

    let firm_id = seed(&app).await?;
    let old = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?;
    let id = create_record(
        firm_id,
        &old.encrypt_string("Nome")?,
        &old.encrypt_string("[\"Outra pessoa\"]")?,
    )
    .await?;
    app.command("sealed:rotate-keys").await.assert_successful();
    let (subject, opponents) = query!(
        "SELECT subject_name, opposing_party_names FROM crm_conflict_records WHERE firm_id = {firm_id} AND id = {id}"
    )
    .select_one_as::<(Encrypted<String>, Encrypted<String>)>()
    .await?
    .unwrap();
    assert_eq!(subject.as_str(), "Nome");
    assert_eq!(opponents.as_str(), "[\"Outra pessoa\"]");
    assert!(!subject.uses_previous_key() && !opponents.uses_previous_key());
    Ok(())
}
