use app::http::handlers::agenda::local_today;
use app::models::document_obligation::{DEFAULT_LEAD_DAYS, KIND_VENCIMENTO_DOCUMENTO, RECURRENCE_NONE, STATUS_ABERTA};
use app::models::{Contact, DocumentObligation, Hearing, LegalCase, Publication, StagnationAlert, Task};
use app::services::{invoicing, timesheets};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use crate::common::finance::{category, member_id};
use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

use super::{enable_mcp, issue_mcp_bearer, mcp_tool_call};

#[laravel::test]
async fn mcp_excludes_sealed_case_invoice_receivables_from_finance_tools(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm.id, admin.id).await?;
    let (_, bearer) = issue_mcp_bearer(firm.id, &admin).await?;

    let client = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "client",
        status: "active",
        name: "Cliente Fatura Sigilosa",
    })
    .await?;
    let mut sealed = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(client.id),
        responsible_user_id: Some(admin.id),
        title: "Processo Faturado Sigiloso",
    })
    .await?;
    let sealed_title_id = emit_invoice_for_case(firm.id, admin.id, client.id, sealed.id, 99_900).await?;
    sealed.seal(admin.id).await?;

    assert_invoice_title_excluded(&app, &bearer, sealed_title_id).await;
    Ok(())
}

async fn emit_invoice_for_case(
    firm_id: i64,
    admin_id: i64,
    client_id: i64,
    case_id: i64,
    amount_cents: i64,
) -> laravel::Result<i64> {
    let today = local_today()?;
    let (due_on, issued_on) = (today.saturating_add(5.days()).to_string(), today.to_string());
    let competence = format!("{:04}-{:02}-01", today.year(), today.month());
    let entry_id = insert_approved_entry(firm_id, admin_id, case_id, &issued_on, amount_cents).await?;
    let draft_id = invoicing::create_draft(
        firm_id,
        client_id,
        &[entry_id],
        &competence,
        false,
        None,
        None,
        admin_id,
    )
    .await?;
    let cat_id = category(firm_id, "honorarios_contratuais").await?;
    invoicing::emit(firm_id, draft_id, cat_id, &due_on, &issued_on, admin_id).await?;
    let title_id: i64 =
        db::query!("SELECT receivable_title_id FROM invoices WHERE firm_id = {firm_id} AND id = {draft_id}")
            .scalar()
            .await?
            .expect("receivable title");
    Ok(title_id)
}

async fn insert_approved_entry(
    firm_id: i64,
    admin_id: i64,
    case_id: i64,
    worked_on: &str,
    amount_cents: i64,
) -> laravel::Result<i64> {
    let mid = member_id(firm_id, admin_id).await?;
    let desc = timesheets::encrypt_description("Horas sigilosas")?;
    let id: i64 = db::query!(
        "INSERT INTO time_entries (firm_id, membership_id, legal_case_id, worked_on, minutes, description, billable, status, rate_cents_snapshot, band_code_snapshot)
         VALUES ({firm_id}, {mid}, {case_id}, {worked_on}::date, 60, {desc}, true, 'aprovado', {amount_cents}, 'associado_pleno')
         RETURNING id"
    )
    .scalar()
    .await?
    .expect("time entry");
    Ok(id)
}

async fn assert_invoice_title_excluded(app: &Application, bearer: &str, sealed_title_id: i64) {
    let summary = mcp_tool_call(app, bearer, "resumo_financeiro", json!({})).await;
    summary.assert_ok();
    let rec = &summary.json()["result"]["structuredContent"]["receivable"];
    assert_eq!(
        rec["open_in_period_count"], 0,
        "sealed invoice leaked into resumo_financeiro: {rec}"
    );
    assert_eq!(rec["open_in_period"], "R$ 0,00");

    let titles = mcp_tool_call(app, bearer, "listar_titulos_abertos", json!({ "kind": "receber" })).await;
    titles.assert_ok();
    let body = &titles.json()["result"]["structuredContent"];
    assert_eq!(body["restricted_count"], 0);
    let ids: Vec<i64> = body["titles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect();
    assert!(
        !ids.contains(&sealed_title_id),
        "sealed invoice title leaked into listar_titulos_abertos"
    );
}

#[laravel::test]
async fn mcp_uniform_not_found_across_all_case_scoped_tools(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm.id, admin.id).await?;
    let (_, bearer) = issue_mcp_bearer(firm.id, &admin).await?;

    let mut sealed = create!(LegalCase::factory() { firm_id: firm.id, title: "Segredo Caso Direto" }).await?;
    sealed.seal(admin.id).await?;

    for tool in [
        "list_case_deadlines",
        "list_case_publications",
        "list_case_documents",
        "get_case_financial_summary",
    ] {
        let sealed_res = mcp_tool_call(&app, &bearer, tool, json!({ "legal_case_id": sealed.id })).await;
        let missing_res = mcp_tool_call(&app, &bearer, tool, json!({ "legal_case_id": 999_999_999 })).await;
        sealed_res.assert_ok();
        missing_res.assert_ok();
        assert_eq!(sealed_res.json()["result"]["isError"], json!(true), "{tool} must error");
        assert_eq!(
            sealed_res.json(),
            missing_res.json(),
            "{tool} must return uniform not-found"
        );
    }
    Ok(())
}

#[laravel::test]
async fn mcp_excludes_sealed_cases_from_all_remaining_list_and_aggregate_tools(
    app: Application,
) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm.id, admin.id).await?;
    let (_, bearer) = issue_mcp_bearer(firm.id, &admin).await?;

    let mut sealed = create!(LegalCase::factory() { firm_id: firm.id, title: "Segredo Listas MCP" }).await?;
    seed_sealed_case_items(firm.id, admin.id, sealed.id).await?;
    sealed.seal(admin.id).await?;

    assert_sealed_excluded_in_listings(&app, &bearer, sealed.id).await;
    assert_sealed_hours_excluded(&app, &bearer).await;
    Ok(())
}

async fn seed_sealed_case_items(firm_id: i64, admin_id: i64, case_id: i64) -> laravel::Result<()> {
    let today = local_today()?;
    let due_on = today.saturating_add(2.days());
    create!(Hearing::factory() { firm_id, legal_case_id: case_id, responsible_user_id: Some(admin_id) }).await?;
    create!(Publication::factory() { firm_id, legal_case_id: Some(case_id), status: "new" }).await?;
    create!(StagnationAlert::factory() { firm_id, legal_case_id: case_id, status: "open" }).await?;
    create!(Task::factory() { firm_id, legal_case_id: Some(case_id), assignee_id: Some(admin_id), due_on: Some(due_on) }).await?;
    insert_sealed_obligation(firm_id, admin_id, case_id, due_on).await?;

    let mid = member_id(firm_id, admin_id).await?;
    let desc = timesheets::encrypt_description("Horas no sigiloso")?;
    let worked = today.to_string();
    db::query!(
        "INSERT INTO time_entries (firm_id, membership_id, legal_case_id, worked_on, minutes, description, billable, status)
         VALUES ({firm_id}, {mid}, {case_id}, {worked}::date, 90, {desc}, true, 'rascunho')"
    )
    .statement()
    .await?;
    Ok(())
}

async fn insert_sealed_obligation(
    firm_id: i64,
    admin_id: i64,
    case_id: i64,
    due_on: laravel::time::civil::Date,
) -> laravel::Result<()> {
    create!(DocumentObligation {
        firm_id,
        kind: KIND_VENCIMENTO_DOCUMENTO.to_string(),
        title_encrypted: "Procuração do processo sigiloso",
        notes_encrypted: None,
        legal_case_id: Some(case_id),
        contact_id: None,
        vault_document_id: None,
        due_on,
        series_start_on: due_on,
        occurrence_index: 1,
        recurrence_kind: RECURRENCE_NONE.to_string(),
        recurrence_interval_days: None,
        recurrence_ends_on: None,
        lead_days: DEFAULT_LEAD_DAYS.to_string(),
        responsible_user_id: Some(admin_id),
        status: STATUS_ABERTA.to_string(),
        snoozed_until: None,
        snooze_count: 0,
        renewed_from_id: None,
        closed_at: None,
        closed_by_user_id: None,
        created_by_user_id: Some(admin_id),
        updated_by_user_id: Some(admin_id),
        revision: 0,
    })
    .await?;
    Ok(())
}

async fn assert_sealed_excluded_in_listings(app: &Application, bearer: &str, sealed_id: i64) {
    let checks = [
        ("listar_audiencias", json!({}), "items"),
        ("listar_publicacoes_novas", json!({}), "publications"),
        ("listar_processos_parados", json!({}), "alerts"),
        ("listar_agenda", json!({}), "items"),
        ("listar_vencimentos", json!({ "days": 30 }), "obligations"),
    ];
    for (tool, args, key) in checks {
        let res = mcp_tool_call(app, bearer, tool, args).await;
        res.assert_ok();
        let body = &res.json()["result"]["structuredContent"];
        assert_eq!(body["restricted_count"], 0, "{tool} leaked restricted_count");
        let leaked = body[key]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["legal_case_id"] == sealed_id);
        assert!(!leaked, "{tool} leaked sealed case {sealed_id}");
    }
}

async fn assert_sealed_hours_excluded(app: &Application, bearer: &str) {
    let res = mcp_tool_call(app, bearer, "resumo_horas", json!({})).await;
    res.assert_ok();
    assert_eq!(res.json()["result"]["structuredContent"]["total"], "0:00");
}
