use crate::common::members::member_with_permissions;
use crate::common::pdf::{change_while_drawing, fake_renderer};

use super::{Fixture, all_drafts_for_case, clause_input, draft_count, fixture, publish_template};
use app::config::filesystems::VAULT_DISK;
use app::models::{Contact, LEVEL_CONFIDENCIAL, LEVEL_SIGILOSO, LegalCase, VaultDocument};
use app::services::client_documents::{self, ClientDocument, Writer};
use app::services::document_templates::generation;
use app::services::document_templates::versioning::{self, TemplateInput};
use app::services::nfse;
use app::services::pdf::FakePdfRenderer;
use app::services::rag::extract::extract_text;
use app::services::vault;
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
    let renderer = fake_renderer(&app);
    let firm_id = f.firm.id;

    let contact = seed_contact_with_tax_id(firm_id).await?;
    let contact_id = contact.id;
    let case_id = seed_confidential_case(&f, contact_id).await?;
    let template_id = seed_contract_template(&f).await?;

    assert_preview_names_the_records(&app, &f, template_id, case_id, contact_id).await;

    // A confidencial case the user may see: the draft is rascunho with the case's level and links both.
    let request = "req-contrato-0001";
    assert_confidential_draft(&app, &f, template_id, case_id, contact_id, request).await?;
    assert_drawn_with_case_data(&renderer);

    // Idempotent: the same request id returns the same document and creates no second one.
    app.post(format!("/erp/juridico/modelos/{template_id}/gerar"))
        .acting_as(&f.admin)
        .json(json!({ "request_id": request, "legal_case_id": case_id, "contact_id": contact_id }))
        .await
        .assert_status(302);
    assert_eq!(all_drafts_for_case(firm_id, case_id).await?, 1);

    assert_sealed_case_needs_typed_value(&app, &f, contact_id).await?;
    assert_outsiders_are_refused(&app, &f, template_id, request, contact_id).await?;
    assert_restricted_template_is_closed(&app, &f).await?;
    Ok(())
}

/// The review page opens for a user who may see the case, and its pickers show the chosen records (#519).
async fn assert_preview_names_the_records(app: &Application, f: &Fixture, template: i64, case: i64, contact: i64) {
    app.get(format!(
        "/erp/juridico/modelos/{template}/gerar?legal_case_id={case}&contact_id={contact}"
    ))
    .acting_as(&f.admin)
    .await
    .assert_status(200)
    .assert_inertia()
    .equals("legal_case.id", case)
    .equals("contact.label", "Maria Teste")
    .equals("case_has_client", true);
}

fn assert_drawn_with_case_data(renderer: &FakePdfRenderer) {
    let drawn = renderer.pages()[0]
        .html
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        drawn.contains("Cliente: Maria Teste, CPF 529.982.247-25. Honorários de R$ 1.500,00."),
        "{drawn}"
    );
}

/// A contact with a tax id (CPF), which must be encrypted at rest and never shown in previews of other cases.
async fn seed_contact_with_tax_id(firm_id: i64) -> laravel::Result<Contact> {
    let contact = create!(Contact::factory() {
        firm_id: firm_id,
        name: "Maria Teste",
    })
    .await?;
    let document = ClientDocument::parse("52998224725").unwrap();
    client_documents::save(firm_id, contact.id, &document, Writer::default()).await?;
    Ok(contact)
}

/// A confidencial case the admin is responsible for.
async fn seed_confidential_case(f: &Fixture, contact_id: i64) -> laravel::Result<i64> {
    let case = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        title: "Processo confidencial",
        responsible_user_id: f.admin.id,
        contact_id: contact_id,
        confidentiality_level: LEVEL_CONFIDENCIAL.to_string(),
        contracted_fee_cents: 150_000,
    })
    .await?;
    Ok(case.id)
}

/// A published contract template that cites a clause and the client and fee placeholders.
async fn seed_contract_template(f: &Fixture) -> laravel::Result<i64> {
    let clause_id = versioning::create_clause(
        f.firm.id,
        f.admin.id,
        clause_input("Honorários de teste", "Honorários de {{honorarios.contratados}}."),
    )
    .await?;
    let source = format!("Cliente: {{{{cliente.nome}}}}, CPF {{{{cliente.documento}}}}. {{{{clausula:{clause_id}}}}}");
    publish_template(
        f,
        TemplateInput {
            name: "Contrato de teste",
            document_type: "contract",
            restricted: false,
            source: &source,
            change_note: None,
        },
    )
    .await
}

/// The draft for `request` is rascunho with the case's confidentiality, linked to a PDF in the Vault.
async fn assert_confidential_draft(
    app: &Application,
    f: &Fixture,
    template_id: i64,
    case_id: i64,
    contact_id: i64,
    request: &str,
) -> laravel::Result<()> {
    let firm_id = f.firm.id;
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
    assert_draft_is_recorded(firm_id, request).await
}

/// The draft's Vault document is a PDF in `rascunho`, and its pinned clause versions are recorded.
async fn assert_draft_is_recorded(firm_id: i64, request: &str) -> laravel::Result<()> {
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
    let text = extract_text("application/pdf", &vault::contents(&stored).await?).expect("the draft is searchable");
    assert!(text.contains("Página 1 de 1"), "the file the renderer made: {text}");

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
    Ok(())
}

/// A sealed case's data is never resolved: a placeholder blocks the draft until the user types its value. Typing the
/// number shows the conditional block, so the review page asks for the court too.
async fn assert_sealed_case_needs_typed_value(app: &Application, f: &Fixture, contact_id: i64) -> laravel::Result<()> {
    let firm_id = f.firm.id;
    let mut sealed = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Processo sigiloso",
        responsible_user_id: f.admin.id,
        contact_id: contact_id,
        contracted_fee_cents: 99_900,
    })
    .await?;
    sealed.seal(f.admin.id).await?;
    let sealed_id = sealed.id;
    assert_only_complete_values_generate(app, f, sealed_id, contact_id).await?;
    let draft = VaultDocument::query()
        .filter(VaultDocument::legal_case_id.eq(sealed_id))
        .first_or_fail()
        .await?;
    assert_eq!(draft.confidentiality_level, LEVEL_SIGILOSO);
    Ok(())
}

/// The review page asks for both gaps, and leaving either one blank creates nothing.
async fn assert_only_complete_values_generate(
    app: &Application,
    f: &Fixture,
    sealed_id: i64,
    contact_id: i64,
) -> laravel::Result<()> {
    let numbered = numbered_template(f).await?;
    assert_eq!(
        fields_to_type(f, numbered, sealed_id, contact_id).await?,
        ["processo.numero", "processo.tribunal"]
    );

    let number = "1001234-56.2026.8.26.0100";
    for (typed, status, drafts) in [
        (json!({}), 422, 0),
        (json!({ "processo.numero": number }), 422, 0),
        (
            json!({ "processo.numero": " \n\t ", "processo.tribunal": "TJSP" }),
            422,
            0,
        ),
        (
            json!({ "processo.numero": number, "processo.tribunal": "TJSP" }),
            302,
            1,
        ),
    ] {
        let answer = generate_with(app, f, (numbered, sealed_id, contact_id), &typed).await;
        assert_eq!(answer, status, "{typed}");
        assert_eq!(all_drafts_for_case(f.firm.id, sealed_id).await?, drafts, "{typed}");
    }
    Ok(())
}

/// The status of generating `(template, case, contact)` with these typed values.
async fn generate_with(app: &Application, f: &Fixture, target: (i64, i64, i64), typed: &serde_json::Value) -> u16 {
    let (template_id, case_id, contact_id) = target;
    app.post(format!("/erp/juridico/modelos/{template_id}/gerar"))
        .acting_as(&f.admin)
        .json(json!({
            "request_id": uuid::Uuid::new_v4().to_string(),
            "legal_case_id": case_id,
            "contact_id": contact_id,
            "values_json": typed.to_string(),
        }))
        .await
        .status()
        .as_u16()
}

async fn numbered_template(f: &Fixture) -> laravel::Result<i64> {
    publish_template(
        f,
        TemplateInput {
            name: "Petição de teste",
            document_type: "petition",
            restricted: false,
            source: "Processo {{processo.numero}} para {{cliente.nome}}.\n{{#se processo.numero}}Tribunal: {{processo.tribunal}}.{{/se}}",
            change_note: None,
        },
    )
    .await
}

/// The gaps the review page offers to fill in.
async fn fields_to_type(f: &Fixture, template_id: i64, case_id: i64, contact_id: i64) -> laravel::Result<Vec<String>> {
    let preview = generation::preview(&f.admin, f.firm.id, template_id, Some(case_id), Some(contact_id)).await?;
    Ok(preview.missing)
}

/// A case without a number, such as an extrajudicial one, has a gap the user can fill in.
#[laravel::test]
async fn a_case_without_a_number_asks_for_it(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    fake_renderer(&app);
    let contact = create!(Contact::factory() { firm_id: f.firm.id, name: "Maria Teste" }).await?;
    let case = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        responsible_user_id: f.admin.id,
        contact_id: contact.id,
        case_number: None::<String>,
        court: Some("TJSP".to_string()),
    })
    .await?;
    let template = numbered_template(&f).await?;
    assert_eq!(
        fields_to_type(&f, template, case.id, contact.id).await?,
        ["processo.numero"]
    );

    let typed = json!({ "processo.numero": "Consulta 12" });
    assert_eq!(
        generate_with(&app, &f, (template, case.id, contact.id), &typed).await,
        302
    );
    assert_eq!(all_drafts_for_case(f.firm.id, case.id).await?, 1);
    Ok(())
}

/// Replays by another user and cross-firm case ids return 404 (no existence leak); missing permission returns 403.
async fn assert_outsiders_are_refused(
    app: &Application,
    f: &Fixture,
    template_id: i64,
    request: &str,
    contact_id: i64,
) -> laravel::Result<()> {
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

    // Another user with usar cannot replay someone else's request: 404, no existence leak.
    app.post(format!("/erp/juridico/modelos/{template_id}/gerar"))
        .acting_as(&f.supervised)
        .json(json!({ "request_id": request, "contact_id": contact_id }))
        .await
        .assert_status(404);

    // Missing permission: 403.
    app.get(format!("/erp/juridico/modelos/{template_id}/gerar"))
        .acting_as(&f.collaborator)
        .await
        .assert_status(403);
    Ok(())
}

/// Restricted templates are closed to users without modelos.gerir.
async fn assert_restricted_template_is_closed(app: &Application, f: &Fixture) -> laravel::Result<()> {
    let restricted = publish_template(
        f,
        TemplateInput {
            name: "Restrito de teste",
            document_type: "other",
            restricted: true,
            source: "Texto restrito para {{cliente.nome}}.",
            change_note: None,
        },
    )
    .await?;
    app.get(format!("/erp/juridico/modelos/{restricted}/gerar"))
        .acting_as(&f.supervised)
        .await
        .assert_status(403);
    Ok(())
}

/// Without the PDF service the user gets a clear answer, and no half-made draft stays behind.
#[laravel::test]
async fn nothing_is_stored_when_the_pdf_cannot_be_made(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let contact = seed_contact_with_tax_id(f.firm.id).await?;
    let case_id = seed_confidential_case(&f, contact.id).await?;
    let template = seed_contract_template(&f).await?;
    let answer = generate_with(&app, &f, (template, case_id, contact.id), &json!({})).await;
    assert_eq!(answer, 503);
    assert_eq!(all_drafts_for_case(f.firm.id, case_id).await?, 0);
    Ok(())
}

/// Another person changes the data while the PDF is being drawn: the draft follows the new rules, or is not stored.
#[laravel::test]
async fn data_changed_while_drawing_is_read_again(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let contact = seed_contact_with_tax_id(f.firm.id).await?;
    let case_id = seed_confidential_case(&f, contact.id).await?;
    let template = seed_contract_template(&f).await?;
    let target = (template, case_id, contact.id);

    let rename = "UPDATE contacts SET name = 'Outra' WHERE id = $1";
    change_while_drawing(&app, rename, contact.id);
    assert_eq!(
        generate_with(&app, &f, target, &json!({})).await,
        409,
        "the page has the old name"
    );
    let seal = "UPDATE legal_cases SET is_sealed = true WHERE id = $1";
    change_while_drawing(&app, seal, case_id);
    assert_eq!(
        generate_with(&app, &f, target, &json!({})).await,
        409,
        "its data is hidden now"
    );
    assert_eq!(all_drafts_for_case(f.firm.id, case_id).await?, 0);

    db::query!("UPDATE legal_cases SET is_sealed = false, confidentiality_level = 'normal' WHERE id = {case_id}")
        .update()
        .await?;
    let raise = "UPDATE legal_cases SET confidentiality_level = 'confidencial' WHERE id = $1";
    change_while_drawing(&app, raise, case_id);
    assert_eq!(generate_with(&app, &f, target, &json!({})).await, 302);
    assert_eq!(
        draft_count(f.firm.id, case_id).await?,
        1,
        "stored with the level of now"
    );
    Ok(())
}

async fn seed_address(f: &Fixture, contact_id: i64) -> laravel::Result<()> {
    let address = nfse::ClientAddress {
        street: "Rua das Acácias".into(),
        number: "10".into(),
        district: "Centro".into(),
        city_ibge: "3550308".into(),
        state: "SP".into(),
        postal_code: "01000000".into(),
        ..nfse::ClientAddress::default()
    };
    let details = nfse::ClientDetails {
        address: Some(address),
        ..nfse::ClientDetails::default()
    };
    nfse::save_client_details(f.firm.id, contact_id, f.admin.id, details).await
}

/// The address and the whole number are for those who may edit contacts. The others type the address (ADR 0096).
#[laravel::test]
async fn the_address_and_the_whole_number_need_the_permission(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let contact = seed_contact_with_tax_id(f.firm.id).await?;
    seed_address(&f, contact.id).await?;
    let input = TemplateInput {
        name: "Declaração de teste",
        document_type: "petition",
        restricted: false,
        source: "{{cliente.documento}}, {{cliente.endereco}}",
        change_note: None,
    };
    let template = publish_template(&f, input).await?;

    let whole = "Rua das Acácias, 10, Centro, São Paulo/SP, CEP 01000-000";
    let clerk = member_with_permissions(&f.firm, &["crm.contacts.view", "modelos.usar"]).await?;
    for (user, number, line) in [(&f.admin, "529.982.247-25", Some(whole)), (&clerk, "••••4725", None)] {
        let preview = generation::preview(user, f.firm.id, template, None, Some(contact.id)).await?;
        let value = |name: &str| {
            let field = preview.fields.iter().find(|field| field.name == name);
            field.and_then(|field| field.value.clone())
        };
        assert_eq!(value("cliente.documento").as_deref(), Some(number));
        assert_eq!(value("cliente.endereco").as_deref(), line);
    }
    Ok(())
}
