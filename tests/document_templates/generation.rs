use super::{all_drafts_for_case, clause_input, draft_count, fixture, latest_version_id};
use app::config::filesystems::VAULT_DISK;
use app::models::{Contact, LEVEL_CONFIDENCIAL, LegalCase, VaultDocument};
use app::services::document_templates::versioning::{self, TemplateInput};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::{db, storage};
use serde_json::json;

#[laravel::test]
async fn generation_resolves_gates_sealed_cases_records_versions_and_is_idempotent(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let firm_id = f.firm.id;

    let contact = create!(Contact::factory() {
        firm_id: f.firm.id,
        name: "Maria Teste",
    })
    .await?;
    let contact_id = contact.id;
    let document = laravel::crypt::encrypt_string("12345678901")?;
    db::query!(
        "UPDATE contacts SET tax_document_encrypted = {document} WHERE firm_id = {firm_id} AND id = {contact_id}"
    )
    .update()
    .await?;

    let case = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        title: "Processo confidencial",
        responsible_user_id: f.admin.id,
        contact_id: contact.id,
        confidentiality_level: LEVEL_CONFIDENCIAL.to_string(),
        contracted_fee_cents: 150_000,
    })
    .await?;
    let case_id = case.id;

    let clause_id = versioning::create_clause(
        f.firm.id,
        f.admin.id,
        clause_input("Honorários de teste", "Honorários de {{honorarios.contratados}}."),
    )
    .await?;
    let source = format!("Cliente: {{{{cliente.nome}}}}, CPF {{{{cliente.documento}}}}. {{{{clausula:{clause_id}}}}}");
    let template_id = versioning::create_template(
        f.firm.id,
        f.admin.id,
        TemplateInput {
            name: "Contrato de teste",
            document_type: "contract",
            restricted: false,
            source: &source,
            change_note: None,
        },
    )
    .await?;
    let version_id = latest_version_id(firm_id, template_id).await?;
    versioning::publish(firm_id, f.admin.id, template_id, 1, version_id).await?;

    // Preview renders for a user who may see the case.
    app.get(format!(
        "/erp/juridico/modelos/{template_id}/gerar?legal_case_id={case_id}&contact_id={contact_id}"
    ))
    .acting_as(&f.admin)
    .await
    .assert_status(200);

    // A confidencial case the user may see: the draft is rascunho with the case's level and links both.
    let request = "req-contrato-0001";
    app.post(format!("/erp/juridico/modelos/{template_id}/gerar"))
        .acting_as(&f.admin)
        .json(json!({ "request_id": request, "legal_case_id": case_id, "contact_id": contact_id }))
        .await
        .assert_status(302);

    assert_eq!(
        draft_count(firm_id, case_id).await?,
        1,
        "rascunho with the case's confidentiality"
    );

    let vault_id = db::query!(
        "SELECT vault_document_id FROM document_generations WHERE firm_id = {firm_id} AND request_id = {request}"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))?;
    let stored = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(vault_id))
        .first_or_fail()
        .await?;
    assert_eq!(stored.mime_type, "application/pdf");
    assert_eq!(stored.lifecycle_state, "rascunho");

    let clause_versions = db::query!(
        "SELECT clause_version_ids FROM document_generations WHERE firm_id = {firm_id} AND request_id = {request}"
    )
    .scalar::<String>()
    .await?
    .unwrap_or_default();
    assert!(
        clause_versions.starts_with('['),
        "pinned clause versions are recorded: {clause_versions}"
    );

    // Idempotent: the same request id returns the same document and creates no second one.
    app.post(format!("/erp/juridico/modelos/{template_id}/gerar"))
        .acting_as(&f.admin)
        .json(json!({ "request_id": request, "legal_case_id": case_id, "contact_id": contact_id }))
        .await
        .assert_status(302);
    assert_eq!(all_drafts_for_case(firm_id, case_id).await?, 1);

    // Another user with usar cannot replay someone else's request: 404, no existence leak.
    app.post(format!("/erp/juridico/modelos/{template_id}/gerar"))
        .acting_as(&f.supervised)
        .json(json!({ "request_id": request, "contact_id": contact_id }))
        .await
        .assert_status(404);

    // Sealed case: its data is never resolved. processo.numero stays missing until the user types it.
    let mut sealed = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        title: "Processo sigiloso",
        responsible_user_id: f.admin.id,
        contact_id: contact.id,
        contracted_fee_cents: 99_900,
    })
    .await?;
    sealed.seal(f.admin.id).await?;
    let sealed_id = sealed.id;
    let numbered = versioning::create_template(
        f.firm.id,
        f.admin.id,
        TemplateInput {
            name: "Petição de teste",
            document_type: "petition",
            restricted: false,
            source: "Processo {{processo.numero}} para {{cliente.nome}}.",
            change_note: None,
        },
    )
    .await?;
    let numbered_version = latest_version_id(firm_id, numbered).await?;
    versioning::publish(firm_id, f.admin.id, numbered, 1, numbered_version).await?;

    app.post(format!("/erp/juridico/modelos/{numbered}/gerar"))
        .acting_as(&f.admin)
        .json(json!({ "request_id": "req-sigiloso-0001", "legal_case_id": sealed_id, "contact_id": contact_id }))
        .await
        .assert_status(422);
    assert_eq!(
        all_drafts_for_case(firm_id, sealed_id).await?,
        0,
        "no draft without the typed value"
    );

    // Cross-firm case ids return 404, the same as a missing case.
    let foreign_case = create!(LegalCase::factory() {
        firm_id: f.foreign_firm.id,
        title: "Caso de outro escritório",
        responsible_user_id: f.foreign_admin.id,
    })
    .await?;
    app.get(format!(
        "/erp/juridico/modelos/{template_id}/gerar?legal_case_id={}",
        foreign_case.id
    ))
    .acting_as(&f.admin)
    .await
    .assert_status(404);

    // Missing permission: 403.
    app.get(format!("/erp/juridico/modelos/{template_id}/gerar"))
        .acting_as(&f.collaborator)
        .await
        .assert_status(403);

    // Restricted templates are closed to users without modelos.gerir.
    let restricted = versioning::create_template(
        f.firm.id,
        f.admin.id,
        TemplateInput {
            name: "Restrito de teste",
            document_type: "other",
            restricted: true,
            source: "Texto restrito para {{cliente.nome}}.",
            change_note: None,
        },
    )
    .await?;
    let restricted_version = latest_version_id(firm_id, restricted).await?;
    versioning::publish(firm_id, f.admin.id, restricted, 1, restricted_version).await?;
    app.get(format!("/erp/juridico/modelos/{restricted}/gerar"))
        .acting_as(&f.supervised)
        .await
        .assert_status(403);
    Ok(())
}
