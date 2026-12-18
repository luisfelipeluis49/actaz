use super::{add, fixture};
use app::models::document_obligation::KIND_VALIDADE_PROCURACAO;
use app::models::{Firm, User};
use laravel::model::create;
use laravel::testing::prelude::*;

// --- HTTP -----------------------------------------------------------------------------------------------------------

fn create_form(title: &str, due: &str) -> [(&'static str, String); 9] {
    [
        ("kind", KIND_VALIDADE_PROCURACAO.to_string()),
        ("title", title.to_string()),
        ("notes", String::new()),
        ("due_on", due.to_string()),
        ("recurrence_kind", "none".to_string()),
        ("recurrence_interval_days", String::new()),
        ("recurrence_ends_on", String::new()),
        ("lead_days", "30,15,7,1".to_string()),
        ("legal_case_id", String::new()),
    ]
}

#[laravel::test]
async fn the_page_needs_membership_and_creation_needs_the_permission(app: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
    let outsider = create!(User::factory() {
        name: "Sem vínculo",
        email: "sem-vinculo-68@example.com",
    })
    .await?;

    app.get("/erp/juridico/vencimentos").await.assert_redirect();
    app.get("/erp/juridico/vencimentos")
        .acting_as(&outsider)
        .await
        .assert_forbidden();
    app.post("/erp/juridico/vencimentos")
        .acting_as(&fx.colaborador)
        .form(create_form("Procuração", "2027-03-10"))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn an_administrator_creates_lists_and_exports_obligations(app: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
    app.post("/erp/juridico/vencimentos")
        .acting_as(&fx.admin)
        .form(create_form("=HYPERLINK(\"x\")", "2027-03-10"))
        .await
        .assert_redirect();

    app.get("/erp/juridico/vencimentos")
        .acting_as(&fx.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Vencimentos/Index")
        .satisfies("rows", |rows: Vec<serde_json::Value>| rows.len() == 1);

    app.get("/erp/juridico/vencimentos/exportar.csv")
        .acting_as(&fx.admin)
        .await
        .assert_ok()
        .assert_header_contains("content-type", "text/csv")
        .assert_header("cache-control", "private, no-store");
    Ok(())
}

#[laravel::test]
async fn foreign_items_are_404_and_stale_tabs_get_409(app: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
    let foreign = create!(Firm::factory() {}).await?;
    let foreign_id = add(foreign.id, &fx.admin, "Outra firma", "2027-03-10", None, None).await?;
    let own_id = add(
        fx.firm.id,
        &fx.admin,
        "Própria firma",
        "2027-03-10",
        Some(fx.admin.id),
        None,
    )
    .await?;

    app.post(format!("/erp/juridico/vencimentos/{foreign_id}/acao"))
        .acting_as(&fx.admin)
        .form([
            ("action", "cumprida"),
            ("revision", "1"),
            ("reason", ""),
            ("next_due_on", ""),
        ])
        .await
        .assert_not_found();

    app.post(format!("/erp/juridico/vencimentos/{own_id}/acao"))
        .acting_as(&fx.admin)
        .form([
            ("action", "cumprida"),
            ("revision", "99"),
            ("reason", ""),
            ("next_due_on", ""),
        ])
        .await
        .assert_status(409);
    Ok(())
}
