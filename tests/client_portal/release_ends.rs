//! What ends the release of a document, for good, and what only pauses it (#519).

use app::models::{Contact, LegalCase};
use app::services::{crm_retention, portal};
use laravel::db::{self, AssertSqlSafe};
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::{Value, json};

use super::document_releases::{NAME, given, is_released, public_id};
use super::release_case;

#[laravel::test]
async fn sealing_a_case_takes_every_release_back_for_good(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let document_id = g.released(&app).await?;
    let id = public_id(document_id).await?;
    g.save_case(&app, json!({ "is_sealed": true })).await;
    assert!(!is_released(document_id).await?);
    g.download(&app, &id).await.assert_status(404);
    let page = app.get(g.case_path()).acting_as(&g.admin).await;
    assert_eq!(page.assert_inertia().prop("portal_releases"), Some(&Value::Null));
    g.release_as(&app, document_id, NAME)
        .await
        .assert_invalid(&["vault_document_id"]);
    assert!(!is_released(document_id).await?);
    Ok(())
}

#[laravel::test]
async fn a_secret_case_serves_nothing_even_with_a_release_left(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let mut g = Box::pin(given(&app)).await?;
    let document_id = g.released(&app).await?;
    let id = public_id(document_id).await?;
    update!(g.legal_case {
        confidentiality_level: "sigiloso".to_owned()
    })
    .await?;
    assert!(is_released(document_id).await?);
    g.download(&app, &id).await.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn a_new_client_of_the_case_inherits_nothing_and_the_old_one_gets_nothing_back(
    app: Application,
) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let document_id = g.released(&app).await?;
    let id = public_id(document_id).await?;
    let other = create!(Contact::factory() { firm_id: g.firm.id, name: "Bruno Outro Cliente" }).await?;
    g.save_case(&app, json!({ "contact_id": other.id })).await;
    g.download(&app, &id).await.assert_status(404);
    assert!(!is_released(document_id).await?);

    g.save_case(&app, json!({})).await;
    release_case(&app, &g.admin, g.legal_case.id, true)
        .await
        .assert_redirect();
    g.download(&app, &id).await.assert_status(404);
    assert_eq!(g.listed(&app).await, Some(Vec::new()));
    Ok(())
}

#[laravel::test]
async fn restricting_moving_or_removing_a_document_ends_its_release_for_good(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let elsewhere = create!(LegalCase::factory() { firm_id: g.firm.id, contact_id: Some(g.contact.id) }).await?;
    let moved = format!("legal_case_id = {}", elsewhere.id);
    for change in [
        "confidentiality_level = 'confidencial'",
        "confidentiality_level = 'sigiloso'",
        "deleted_at = now()",
        "erased_at = now(), deleted_at = now()",
        "legal_case_id = NULL",
        moved.as_str(),
    ] {
        let document_id = g.released(&app).await?;
        let id = public_id(document_id).await?;
        g.download(&app, &id).await.assert_ok();
        db::transaction(async |tx| {
            tx.query(AssertSqlSafe(format!(
                "UPDATE vault_documents SET {change} WHERE id = $1"
            )))
            .bind(document_id)
            .update()
            .await
        })
        .await?;
        g.download(&app, &id).await.assert_status(404);
        assert!(!is_released(document_id).await?, "{change}");
        app.assert_database_has(
            "portal_audit_logs",
            json!({ "action": "portal.document.release_ended", "contact_id": g.contact.id }),
        )
        .await;
    }
    Ok(())
}

#[laravel::test]
async fn a_level_raised_in_the_vault_and_lowered_again_does_not_release_again(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let document_id = g.released(&app).await?;
    for level in ["confidencial", "normal"] {
        app.patch(format!("/erp/juridico/documentos/{document_id}/confidencialidade"))
            .acting_as(&g.admin)
            .json(json!({ "confidentiality_level": level, "reason": "Revisão" }))
            .await
            .assert_redirect();
    }
    assert_eq!(g.listed(&app).await, Some(Vec::new()));
    Ok(())
}

#[laravel::test]
async fn a_suspension_pauses_and_a_revocation_ends_the_releases(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let document_id = g.released(&app).await?;
    let id = public_id(document_id).await?;
    let contact = format!("/erp/crm/contacts/{}/portal", g.contact.id);
    app.post(format!("{contact}/suspender"))
        .acting_as(&g.admin)
        .await
        .assert_redirect();
    g.download(&app, &id).await.assert_redirect_to("/portal/entrar");
    let after = portal::record_download(g.firm.id, g.contact.id, &id, (None, None)).await;
    assert_eq!(after.err().map(|error| error.status().as_u16()), Some(404));
    assert!(is_released(document_id).await?);
    app.post(format!("{contact}/revogar"))
        .acting_as(&g.admin)
        .await
        .assert_redirect();
    assert!(!is_released(document_id).await?);
    Ok(())
}

/// A former client is anonymized at the end of the retention: the contact and its case stay, the release does not.
#[laravel::test]
async fn an_anonymized_client_keeps_no_release(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let document_id = g.released(&app).await?;
    db::query!("UPDATE contacts SET contact_type = 'client', contract_mandate_ended_on = '2027-05-20' WHERE id = {g.contact.id}")
        .update()
        .await?;
    db::query!(
        "UPDATE legal_cases SET status = 'closed', opened_on = '2024-05-20', closed_on = '2027-05-20'
         WHERE id = {g.legal_case.id}"
    )
    .update()
    .await?;
    assert!(is_released(document_id).await?);
    crm_retention::sweep_firm(g.firm.id, date(2040, 1, 1)).await?;
    let anonymized = Contact::find_or_fail(g.contact.id).await?;
    assert_eq!(anonymized.name, "Cliente anonimizado");
    assert_eq!(
        LegalCase::find_or_fail(g.legal_case.id).await?.contact_id,
        Some(g.contact.id)
    );
    assert!(!is_released(document_id).await?);
    Ok(())
}

#[laravel::test]
async fn an_erased_contact_leaves_no_release(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let document_id = g.released(&app).await?;
    // A client with a case is not erased, so the case goes first, without the rule for a new client.
    db::query!("UPDATE legal_cases SET contact_id = NULL WHERE id = {g.legal_case.id}")
        .update()
        .await?;
    assert!(is_released(document_id).await?);
    assert!(Box::pin(crm_retention::request_erasure(g.firm.id, g.contact.id, g.admin.id)).await?);
    assert!(!is_released(document_id).await?);
    Ok(())
}
