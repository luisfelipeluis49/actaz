use super::{Fixture, clause_input, clause_version_count, fixture, latest_version_id, publication_count};
use app::services::document_templates::versioning::{self, TemplateInput};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn clause_versions_are_immutable_and_stale_tabs_get_409(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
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

    assert_history_is_append_only(f.firm.id, clause_id).await
}

/// Each edit adds a version and keeps the old one; the database refuses to rewrite history (ADR 0066).
/// Keep this last in the test: the rewrite aborts the transaction.
async fn assert_history_is_append_only(firm_id: i64, clause_id: i64) -> laravel::Result<()> {
    let versions = clause_version_count(firm_id, clause_id).await?;
    assert_eq!(versions, 2, "each edit adds a version and keeps the old one");

    let rewrite = db::query!("UPDATE document_clause_versions SET body = 'alterado' WHERE clause_id = {clause_id}")
        .update()
        .await;
    assert!(rewrite.is_err(), "clause version history must be append-only");
    Ok(())
}

#[laravel::test]
async fn publish_and_unpublish_follow_revisions_and_keep_history(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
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

    assert_publish_follows_revisions(&app, &f, template_id, version_id).await;

    let history = publication_count(f.firm.id, template_id).await?;
    assert_eq!(history, 2, "publish and unpublish are both recorded");
    Ok(())
}

/// Publishing and unpublishing check the revision each time; stale revisions are refused.
async fn assert_publish_follows_revisions(app: &Application, f: &Fixture, template_id: i64, version_id: i64) {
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
}

#[laravel::test]
async fn saved_templates_reject_unknown_fields_recursion_and_oversize(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    assert_invalid_templates_are_rejected(&app, &f).await;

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

/// Unknown placeholders, oversized sources, and clause recursion are all refused with 422.
async fn assert_invalid_templates_are_rejected(app: &Application, f: &Fixture) {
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
}
