//! Pages that list or show records written with SQL here: one healthy and one whose text no key opens (#519).

use laravel::crypt;

use super::*;
use crate::common::encrypted::{NOT_READABLE, assert_opens, lose, lost, stored};

const HEALTHY: &str = "Texto que ainda se lê";

/// A page, and the record that it shows. `$1` is the firm, `$2` its administrator and `$3` the encrypted text.
struct Listed {
    page: &'static str,
    insert: &'static str,
}

const LISTS: [Listed; 6] = [
    Listed {
        page: "/adm/acesso-emergencial",
        insert: "INSERT INTO break_glass_requests
                     (firm_id, legal_case_id, requester_user_id, justification_encrypted, decision_note_encrypted,
                      status)
                 SELECT $1, max(id), $2, $3, $3, 'rejected' FROM legal_cases WHERE firm_id = $1",
    },
    Listed {
        page: "/adm/eliminacao-documentos",
        insert: "INSERT INTO vault_disposal_requests (firm_id, requested_by_id, reason_encrypted, status)
                 VALUES ($1, $2, $3, 'pending')",
    },
    Listed {
        page: "/erp/juridico/memoria",
        insert: "INSERT INTO firm_memories
                     (firm_id, user_id, scope, status, title_encrypted, content_encrypted, approved_by_id, approved_at)
                 VALUES ($1, $2, 'firm', 'approved', $3, $3, $2, now())",
    },
    Listed {
        page: "/erp/juridico/vencimentos",
        insert: "INSERT INTO document_obligations (firm_id, kind, title_encrypted, notes_encrypted, due_on,
                     series_start_on, responsible_user_id)
                 VALUES ($1, 'vencimento_documento', $3, $3, current_date + 5, current_date + 5, $2)",
    },
    Listed {
        page: "/erp/crm/partes-frequentes",
        insert: "INSERT INTO frequent_opposing_parties (firm_id, name, name_key, reason, marked_by_user_id)
                 VALUES ($1, 'Empresa ' || md5($3), md5($3), $3, $2)",
    },
    Listed {
        page: "CASE",
        insert: "INSERT INTO case_act_explanations (firm_id, legal_case_id, source_kind, source_id, act_kind,
                     structured_facts_json_encrypted, draft_text_encrypted, status, generated_by_user_id)
                 SELECT $1, max(id), 'publication', abs(hashtext($3)), 'despacho', $3, $3, 'draft', $2
                 FROM legal_cases WHERE firm_id = $1",
    },
];

async fn insert(office: &Office, sql: &'static str, text: &str) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query(sql)
            .bind(office.firm.id)
            .bind(office.admin.id)
            .bind(text)
            .insert()
            .await
    })
    .await?;
    Ok(())
}

#[laravel::test]
async fn every_list_keeps_the_healthy_record_beside_the_lost_one(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let case = create!(LegalCase::factory() { firm_id: office.firm.id, title: "Cobrança" }).await?;
    for list in &LISTS {
        // Healthy, lost, healthy: a list that stops at the lost one misses the last.
        for text in [
            crypt::encrypt_string(HEALTHY)?,
            lost()?,
            crypt::encrypt_string(HEALTHY)?,
        ] {
            insert(&office, list.insert, &text).await?;
        }
        let page = if list.page == "CASE" {
            case_path(&case)
        } else {
            list.page.to_owned()
        };
        assert_opens(&app, &office.admin, &page, HEALTHY).await;
    }
    let file = app
        .get("/erp/juridico/vencimentos/exportar.csv")
        .acting_as(&office.admin)
        .await;
    file.assert_ok();
    let text = file.text();
    assert!(
        text.contains(HEALTHY) && text.contains(NOT_READABLE) && !text.contains(PLACEHOLDER),
        "{text}"
    );
    Ok(())
}

async fn incident(office: &Office) -> laravel::Result<i64> {
    let text = crypt::encrypt_string("Senhas trocadas")?;
    let id = db::query!(
        "INSERT INTO security_incidents (firm_id, title, incident_type, detected_at, systems_affected,
             data_categories_affected, severity, containment_measures_encrypted)
         VALUES ({office.firm.id}, 'Notebook perdido', 'outro', now(), 'ERP', 'Nenhuma', 'baixo', {text}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("incident");
    db::query!(
        "INSERT INTO security_incident_events (firm_id, incident_id, event_type, summary_encrypted)
         VALUES ({office.firm.id}, {id}, 'created', {text})"
    )
    .insert()
    .await?;
    lose("security_incidents", "containment_measures_encrypted", id).await?;
    Ok(id)
}

/// The deadline to tell the ANPD does not wait for the support: the incident can be updated with the text lost.
#[laravel::test]
async fn an_incident_can_be_updated_while_its_measures_are_lost(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let id = incident(&office).await?;
    let path = format!("/adm/incidentes/{id}");
    assert_opens(&app, &office.admin, &path, "Notebook perdido").await;
    app.get("/adm/incidentes").acting_as(&office.admin).await.assert_ok();
    let before = stored("security_incidents", "containment_measures_encrypted", id).await?;
    let save = async |revision: i64, measures: &str| {
        app.patch(&path)
            .acting_as(&office.admin)
            .header("accept", "application/json")
            .json(json!({
                "expected_revision": revision, "status": "em_contencao", "relevant_risk": false,
                "containment_measures": measures
            }))
            .await
    };
    save(1, "").await.assert_redirect();
    let after = stored("security_incidents", "containment_measures_encrypted", id).await?;
    assert_eq!(after, before);
    save(2, PLACEHOLDER).await.assert_status(422);
    save(2, "Senhas trocadas de novo").await.assert_redirect();
    save(3, "").await.assert_status(422);
    Ok(())
}

#[laravel::test]
async fn the_governance_notes_survive_a_save_without_them(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let lost = lost()?;
    db::query!(
        "INSERT INTO lgpd_governance_records (firm_id, notes_encrypted) VALUES ({office.firm.id}, {lost})
         ON CONFLICT (firm_id) DO UPDATE SET notes_encrypted = EXCLUDED.notes_encrypted"
    )
    .insert()
    .await?;
    let path = "/adm/lgpd/governanca";
    app.get(path)
        .acting_as(&office.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("governance.notes_unreadable", true)
        .equals("governance.notes", Value::Null);
    app.patch(path)
        .acting_as(&office.admin)
        .json(json!({ "expected_revision": 1, "dpo_name": "Encarregada", "notes": "" }))
        .await
        .assert_redirect();
    let row =
        db::query!("SELECT dpo_name, notes_encrypted FROM lgpd_governance_records WHERE firm_id = {office.firm.id}")
            .select_one_as::<(Option<String>, Option<String>)>()
            .await?
            .expect("record");
    assert_eq!(row, (Some("Encarregada".to_owned()), Some(lost)));
    Ok(())
}

/// The answer to a client is never written from, or replaced by, words that nobody can read.
#[laravel::test]
async fn a_request_of_a_client_opens_with_every_text_lost(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let contact = create!(Contact::factory() { firm_id: office.firm.id, name: "Cliente Solicitante" }).await?;
    let lost = lost()?;
    let id = db::query!(
        "INSERT INTO data_subject_requests (firm_id, contact_id, request_type, channel, received_on, due_on, status,
             identity_verification_method_encrypted, decision_reason_encrypted, response_text_encrypted,
             interim_response_encrypted, interim_response_sent_at)
         VALUES ({office.firm.id}, {contact.id}, 'eliminacao', 'manual', '2026-12-01', '2026-12-16', 'em_analise',
             {lost}, {lost}, {lost}, {lost}, now()) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("request");

    assert_opens(&app, &office.admin, &format!("/adm/lgpd/{id}"), "Cliente Solicitante").await;
    app.get("/adm/lgpd").acting_as(&office.admin).await.assert_ok();
    let page = app.get(format!("/adm/lgpd/{id}")).acting_as(&office.admin).await;
    page.assert_inertia()
        .equals("request.response_text", "")
        .equals("request.response_unreadable", true)
        .equals("request.decision_reason_unreadable", true);
    Ok(())
}
