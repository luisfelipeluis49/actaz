use super::{Fixture, fixture, publish_template};
use crate::common::pdf::fake_renderer;
use app::config::filesystems::VAULT_DISK;
use app::models::{Contact, LegalCase};
use app::services::document_templates::versioning::TemplateInput;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::{db, storage};
use serde_json::json;

#[laravel::test]
async fn contact_erasure_and_vault_disposal_scrub_generated_values(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    fake_renderer(&app);
    let firm_id = f.firm.id;

    let contact_id = seed_client_with_open_case(&f).await?;
    let template_id = publish_template(
        &f,
        TemplateInput {
            name: "Declaração de cliente",
            document_type: "other",
            restricted: false,
            source: "Declaro que {{cliente.nome}} é cliente do escritório.",
            change_note: None,
        },
    )
    .await?;

    // Two drafts: one for the contact erasure, one for Vault disposal.
    for request in ["req-erasure-0001", "req-disposal-0001"] {
        app.post(format!("/erp/juridico/modelos/{template_id}/gerar"))
            .acting_as(&f.admin)
            .json(json!({ "request_id": request, "contact_id": contact_id }))
            .await
            .assert_status(302);
    }

    assert_vault_disposal_scrubs_only_its_draft(firm_id).await?;
    erase_contact_scrubs_remaining_draft(&app, &f, contact_id).await?;

    // Key rotation has nothing stale to re-wrap once the values are gone.
    let rotated = app::services::document_templates::key_rotation::rotate_encrypted_fields().await?;
    assert_eq!(rotated, 0);
    Ok(())
}

/// A contact with an open case goes through partial anonymization (ADR 0063), which scrubs draft values.
async fn seed_client_with_open_case(f: &Fixture) -> laravel::Result<i64> {
    let contact = create!(Contact::factory() {
        firm_id: f.firm.id,
        name: "Cliente Apagável",
        email: Some("apagavel-modelos@exemplo.com.br".to_string()),
        contact_type: "client",
    })
    .await?;
    let contact_id = contact.id;
    create!(LegalCase::factory() {
        firm_id: f.firm.id,
        contact_id: Some(contact_id),
        title: "Ação em curso",
        status: "active",
    })
    .await?;
    Ok(contact_id)
}

/// Vault disposal of one draft scrubs its values, and only that draft.
async fn assert_vault_disposal_scrubs_only_its_draft(firm_id: i64) -> laravel::Result<()> {
    let disposal_vault_id = db::query!(
        "SELECT vault_document_id FROM document_generations
         WHERE firm_id = {firm_id} AND request_id = 'req-disposal-0001'"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))?;
    let disposed = db::transaction(async |tx| {
        app::services::vault::erase_document_and_versions_in(tx, firm_id, disposal_vault_id).await
    })
    .await?;
    assert!(!disposed.is_empty(), "the draft's Vault document is erased");
    let disposed_scrubbed = db::query!(
        "SELECT count(*) FROM document_generations
         WHERE firm_id = {firm_id} AND request_id = 'req-disposal-0001'
           AND values_encrypted IS NULL AND scrubbed_at IS NOT NULL"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(disposed_scrubbed, 1, "Vault disposal scrubs the draft's values");
    let kept_before_erasure = db::query!(
        "SELECT count(*) FROM document_generations
         WHERE firm_id = {firm_id} AND request_id = 'req-erasure-0001' AND values_encrypted IS NOT NULL"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(
        kept_before_erasure, 1,
        "the other draft keeps its values until the contact is erased"
    );
    Ok(())
}

/// Contact erasure scrubs the remaining draft and keeps its record.
async fn erase_contact_scrubs_remaining_draft(app: &Application, f: &Fixture, contact_id: i64) -> laravel::Result<()> {
    let firm_id = f.firm.id;
    let request = app::services::lgpd_requests::create_portal_request(firm_id, contact_id, "eliminacao").await?;
    app.post(format!("/adm/lgpd/{}/decisao-eliminacao", request.id))
        .acting_as(&f.admin)
        .form([
            ("expected_revision", request.revision.to_string()),
            ("status", "atendida".to_string()),
            ("reason", "Processo em curso (art. 7º, VI).".to_string()),
        ])
        .await
        .assert_redirect();
    let erased_scrubbed = db::query!(
        "SELECT count(*) FROM document_generations
         WHERE firm_id = {firm_id} AND request_id = 'req-erasure-0001'
           AND values_encrypted IS NULL AND scrubbed_at IS NOT NULL"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(
        erased_scrubbed, 1,
        "contact erasure scrubs the draft values and keeps the record"
    );
    Ok(())
}
