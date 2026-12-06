use std::fs;
use std::path::PathBuf;

use app::config::filesystems::VAULT_DISK;
use app::models::{Contact, Firm, FirmUser, LEVEL_CONFIDENCIAL, LegalCase, Profile, User, VaultDocument};
use app::seeders;
use app::services::document_templates::starter;
use app::services::document_templates::versioning::{self, ClauseInput, TemplateInput};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::{db, storage};
use serde_json::json;

struct Fixture {
    firm: Firm,
    admin: User,
    collaborator: User,
    supervised: User,
    foreign_admin: User,
    foreign_firm: Firm,
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

async fn fixture(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user_by_email("admin@gammarogoncalves.com.br").await?;
    let collaborator = user_by_email("colaborador@gammarogoncalves.com.br").await?;
    let supervised = user_by_email("supervisionado@gammarogoncalves.com.br").await?;

    let foreign_firm = create!(Firm::factory() {
        name: "Outro Escritório Modelos",
        slug: "outro-escritorio-modelos",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    let foreign_admin = create!(User::factory() {
        name: "Admin Externo Modelos",
        email: "admin-modelos@outro.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: foreign_firm.id,
        user_id: foreign_admin.id,
        profile_id: admin_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    Ok(Fixture {
        firm,
        admin,
        collaborator,
        supervised,
        foreign_admin,
        foreign_firm,
    })
}

fn clause_input<'a>(title: &'a str, body: &'a str) -> ClauseInput<'a> {
    ClauseInput {
        category: "foro",
        title,
        tags: "teste",
        applies_to: None,
        body,
        change_note: Some("inicial"),
    }
}

async fn clause_version_count(firm_id: i64, clause_id: i64) -> laravel::Result<i64> {
    let row = db::query!(
        "SELECT count(*) FROM document_clause_versions WHERE firm_id = {firm_id} AND clause_id = {clause_id}"
    )
    .scalar::<i64>()
    .await?;
    Ok(row.unwrap_or(0))
}

async fn latest_version_id(firm_id: i64, template_id: i64) -> laravel::Result<i64> {
    db::query!(
        "SELECT id FROM document_template_versions WHERE firm_id = {firm_id} AND template_id = {template_id}
         ORDER BY id DESC LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

async fn publication_count(firm_id: i64, template_id: i64) -> laravel::Result<i64> {
    let row = db::query!(
        "SELECT count(*) FROM document_template_publications WHERE firm_id = {firm_id} AND template_id = {template_id}"
    )
    .scalar::<i64>()
    .await?;
    Ok(row.unwrap_or(0))
}

async fn draft_count(firm_id: i64, case_id: i64) -> laravel::Result<i64> {
    let row = db::query!(
        "SELECT count(*) FROM vault_documents
         WHERE firm_id = {firm_id} AND legal_case_id = {case_id}
           AND lifecycle_state = 'rascunho' AND confidentiality_level = 'confidencial'"
    )
    .scalar::<i64>()
    .await?;
    Ok(row.unwrap_or(0))
}

async fn all_drafts_for_case(firm_id: i64, case_id: i64) -> laravel::Result<i64> {
    let row =
        db::query!("SELECT count(*) FROM vault_documents WHERE firm_id = {firm_id} AND legal_case_id = {case_id}")
            .scalar::<i64>()
            .await?;
    Ok(row.unwrap_or(0))
}

#[laravel::test]
async fn clause_versions_are_immutable_and_stale_tabs_get_409(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let clause_id = versioning::create_clause(
        f.firm.id,
        f.admin.id,
        clause_input("Foro de teste", "Foro da comarca de São Paulo."),
    )
    .await?;

    // Stale revision (the clause starts at revision 1): 409, nothing changes.
    app.post(format!("/erp/juridico/modelos/clausulas/{clause_id}/versoes"))
        .acting_as(&f.admin)
        .json(json!({
            "expected_revision": 0,
            "category": "foro",
            "title": "Foro de teste",
            "body": "Outro texto.",
            "tags": "teste",
        }))
        .await
        .assert_status(409);

    app.post(format!("/erp/juridico/modelos/clausulas/{clause_id}/versoes"))
        .acting_as(&f.admin)
        .json(json!({
            "expected_revision": 1,
            "category": "foro",
            "title": "Foro de teste",
            "body": "Foro da comarca de Campinas.",
            "tags": "teste",
            "change_note": "ajuste de comarca",
        }))
        .await
        .assert_status(302);

    let versions = clause_version_count(f.firm.id, clause_id).await?;
    assert_eq!(versions, 2, "each edit adds a version and keeps the old one");

    // Append-only: the database refuses to rewrite history (ADR 0066). Keep this last: it aborts the transaction.
    let rewrite = db::query!("UPDATE document_clause_versions SET body = 'alterado' WHERE clause_id = {clause_id}")
        .update()
        .await;
    assert!(rewrite.is_err(), "clause version history must be append-only");
    Ok(())
}

#[laravel::test]
async fn publish_and_unpublish_follow_revisions_and_keep_history(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let template_id = versioning::create_template(
        f.firm.id,
        f.admin.id,
        TemplateInput {
            name: "Declaração simples",
            document_type: "other",
            restricted: false,
            source: "Declaro que {{cliente.nome}} é cliente do escritório.",
            change_note: None,
        },
    )
    .await?;
    let version_id = latest_version_id(f.firm.id, template_id).await?;

    app.post(format!("/erp/juridico/modelos/{template_id}/publicar"))
        .acting_as(&f.admin)
        .json(json!({ "expected_revision": 0, "version_id": version_id }))
        .await
        .assert_status(409);

    app.post(format!("/erp/juridico/modelos/{template_id}/publicar"))
        .acting_as(&f.admin)
        .json(json!({ "expected_revision": 1, "version_id": version_id }))
        .await
        .assert_status(302);

    app.post(format!("/erp/juridico/modelos/{template_id}/publicar"))
        .acting_as(&f.admin)
        .json(json!({ "expected_revision": 2, "version_id": version_id }))
        .await
        .assert_status(422);

    app.post(format!("/erp/juridico/modelos/{template_id}/despublicar"))
        .acting_as(&f.admin)
        .json(json!({ "expected_revision": 2 }))
        .await
        .assert_status(302);

    app.post(format!("/erp/juridico/modelos/{template_id}/despublicar"))
        .acting_as(&f.admin)
        .json(json!({ "expected_revision": 3 }))
        .await
        .assert_status(422);

    let history = publication_count(f.firm.id, template_id).await?;
    assert_eq!(history, 2, "publish and unpublish are both recorded");
    Ok(())
}

#[laravel::test]
async fn saved_templates_reject_unknown_fields_recursion_and_oversize(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;

    app.post("/erp/juridico/modelos")
        .acting_as(&f.admin)
        .json(json!({
            "name": "Campo inventado",
            "document_type": "other",
            "source": "Olá {{cliente.senha}}",
        }))
        .await
        .assert_status(422);

    app.post("/erp/juridico/modelos")
        .acting_as(&f.admin)
        .json(json!({
            "name": "Texto grande",
            "document_type": "other",
            "source": "a".repeat(70_000),
        }))
        .await
        .assert_status(422);

    // Clause bodies cannot reference clauses (no recursion by construction).
    app.post("/erp/juridico/modelos/clausulas")
        .acting_as(&f.admin)
        .json(json!({
            "category": "foro",
            "title": "Recursiva",
            "body": "Veja {{clausula:1}}",
        }))
        .await
        .assert_status(422);

    // HTML is stored as text and rendered escaped: the template is accepted, nothing executes.
    app.post("/erp/juridico/modelos")
        .acting_as(&f.admin)
        .json(json!({
            "name": "Texto com marcação",
            "document_type": "other",
            "source": "<script>alert(1)</script> {{cliente.nome}}",
        }))
        .await
        .assert_status(302);
    Ok(())
}

#[laravel::test]
async fn generation_resolves_gates_sealed_cases_records_versions_and_is_idempotent(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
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

#[laravel::test]
async fn starter_content_loads_once_and_is_marked(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let first = Box::pin(starter::load(f.firm.id, f.admin.id)).await?;
    assert_eq!(first.clauses_created, 5);
    assert_eq!(first.templates_created, 2);
    let second = Box::pin(starter::load(f.firm.id, f.admin.id)).await?;
    assert_eq!(
        second,
        starter::StarterReport::default(),
        "loading again changes nothing"
    );

    let firm_id = f.firm.id;
    let unmarked = db::query!(
        "SELECT count(*) FROM document_template_versions v
         JOIN document_templates t ON t.id = v.template_id
         WHERE t.firm_id = {firm_id} AND t.name LIKE 'Modelo inicial: %'
           AND (v.change_note IS NULL OR v.change_note <> 'modelo inicial: revisar antes do uso')"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(unmarked, 0, "every starter version carries the review note");
    Ok(())
}

#[test]
fn document_template_modules_make_no_model_or_agent_calls() {
    // ADR 0066: no LLM calls in this issue. Scan the module source for agent, model, and RAG paths.
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/services/document_templates");
    let forbidden = [
        "gemini",
        "openai",
        "llm",
        "agents::",
        "agent_runtime",
        "rag::",
        "anthropic",
    ];
    let mut scanned = 0;
    for entry in fs::read_dir(&dir).expect("module directory exists").flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        scanned += 1;
        let source = fs::read_to_string(&path).expect("readable source").to_lowercase();
        for token in forbidden {
            assert!(!source.contains(token), "{} must not reference {token}", path.display());
        }
    }
    assert!(scanned >= 6, "expected the document template modules to be scanned");
}

#[laravel::test]
async fn contact_erasure_and_vault_disposal_scrub_generated_values(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let firm_id = f.firm.id;

    // A contact with an open case goes through partial anonymization (ADR 0063), which scrubs draft values.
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

    let template_id = versioning::create_template(
        f.firm.id,
        f.admin.id,
        TemplateInput {
            name: "Declaração de cliente",
            document_type: "other",
            restricted: false,
            source: "Declaro que {{cliente.nome}} é cliente do escritório.",
            change_note: None,
        },
    )
    .await?;
    let version_id = latest_version_id(firm_id, template_id).await?;
    versioning::publish(firm_id, f.admin.id, template_id, 1, version_id).await?;

    // Two drafts: one for the contact erasure, one for Vault disposal.
    for request in ["req-erasure-0001", "req-disposal-0001"] {
        app.post(format!("/erp/juridico/modelos/{template_id}/gerar"))
            .acting_as(&f.admin)
            .json(json!({ "request_id": request, "contact_id": contact_id }))
            .await
            .assert_status(302);
    }

    // Vault disposal of one draft scrubs its values, and only that draft.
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

    // Contact erasure scrubs the remaining draft and keeps its record.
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

    // Key rotation has nothing stale to re-wrap once the values are gone.
    let rotated = app::services::document_templates::generation::rotate_encrypted_fields().await?;
    assert_eq!(rotated, 0);
    Ok(())
}
