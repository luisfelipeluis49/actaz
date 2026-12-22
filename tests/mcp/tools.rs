use app::models::rag_chunk::SOURCE_LEGAL_CASE;
use app::models::{ActivityLog, Contact, Deadline, Firm, LegalCase};
use laravel::crypt::encrypt_string;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;

use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

use super::{enable_mcp, issue_mcp_bearer, mcp_tool_call};

#[laravel::test]
async fn mcp_reads_open_case_deadlines_and_contacts_and_audits_ids_only(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm.id, admin.id).await?;
    let (token_id, bearer) = issue_mcp_bearer(firm.id, &admin).await?;

    let open_case = create!(LegalCase::factory() { firm_id: firm.id, title: "Ação Indenizatória Aberta" }).await?;
    create!(Deadline::factory() { firm_id: firm.id, legal_case_id: open_case.id, title: "Contestação Aberta" }).await?;
    let contact = create!(Contact::factory() { firm_id: firm.id, name: "Maria Helena Silva" }).await?;

    let summary = mcp_tool_call(
        &app,
        &bearer,
        "get_case_summary",
        json!({ "legal_case_id": open_case.id }),
    )
    .await;
    summary.assert_ok();
    assert_eq!(summary.json()["result"]["isError"], json!(false));
    assert_eq!(
        summary.json()["result"]["structuredContent"]["case"]["id"],
        open_case.id
    );

    let deadlines = mcp_tool_call(&app, &bearer, "listar_prazos_abertos", json!({ "days": 60 })).await;
    deadlines.assert_ok();
    assert!(array_contains_id(
        &deadlines.json(),
        "deadlines",
        "legal_case_id",
        open_case.id
    ));

    let contacts = mcp_tool_call(&app, &bearer, "buscar_contatos", json!({ "query": "Maria Helena" })).await;
    contacts.assert_ok();
    assert!(array_contains_id(&contacts.json(), "contacts", "id", contact.id));

    assert_audit_logs_ids_only(firm.id, token_id, open_case.id).await
}

fn array_contains_id(body: &Value, list_key: &str, id_key: &str, expected: i64) -> bool {
    body["result"]["structuredContent"][list_key]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row[id_key] == expected)
}

async fn assert_audit_logs_ids_only(firm_id: i64, token_id: i64, open_case_id: i64) -> laravel::Result<()> {
    let logs = ActivityLog::query()
        .filter(ActivityLog::firm_id.eq(firm_id) & ActivityLog::action.eq("mcp.tool_called"))
        .get()
        .await?;
    assert!(logs.len() >= 3);
    let summary_log = logs
        .iter()
        .find(|row| row.metadata["tool_name"] == "get_case_summary")
        .expect("get_case_summary audit log");
    assert_eq!(summary_log.metadata["token_id"], token_id);
    assert_eq!(summary_log.metadata["legal_case_id"], open_case_id);
    assert_eq!(summary_log.metadata["outcome"], "ok");

    for log in &logs {
        let dumped = log.metadata.to_string();
        assert!(!dumped.contains("Maria Helena"), "audit leaked query PII: {dumped}");
        assert!(!dumped.contains("Indenizatória"), "audit leaked case title: {dumped}");
    }
    Ok(())
}

#[laravel::test]
async fn mcp_unconditionally_excludes_sealed_and_foreign_cases_even_for_admin(app: Application) -> laravel::Result<()> {
    let firm_a = seeded_firm().await?;
    let admin_a = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm_a.id, admin_a.id).await?;
    let (_, bearer) = issue_mcp_bearer(firm_a.id, &admin_a).await?;

    let firm_b = create!(Firm::factory() {}).await?;
    let open = create!(LegalCase::factory() { firm_id: firm_a.id, title: "Processo Visível MCP" }).await?;
    let mut sealed = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Segredo Absoluto MCP",
        case_number: Some("0001234-56.2026.8.26.0100".to_string()),
    })
    .await?;
    sealed.seal(admin_a.id).await?;
    let foreign_case = create!(LegalCase::factory() { firm_id: firm_b.id, title: "Processo Outro Escritório" }).await?;
    create!(Contact::factory() { firm_id: firm_b.id, name: "Contato Outro Escritório" }).await?;

    create!(Deadline::factory() { firm_id: firm_a.id, legal_case_id: open.id, title: "Prazo Visível" }).await?;
    create!(Deadline::factory() { firm_id: firm_a.id, legal_case_id: sealed.id, title: "Prazo Sigiloso" }).await?;

    assert_uniform_not_found(&app, &bearer, sealed.id, foreign_case.id).await;
    assert_sealed_excluded_from_lists(&app, &bearer, open.id, sealed.id).await;
    assert_foreign_contact_hidden(&app, &bearer).await;
    assert_sealed_case_id_not_audited(firm_a.id, sealed.id).await
}

async fn assert_uniform_not_found(app: &Application, bearer: &str, sealed_id: i64, foreign_id: i64) {
    let sealed_res = mcp_tool_call(app, bearer, "get_case_summary", json!({ "legal_case_id": sealed_id })).await;
    let foreign_res = mcp_tool_call(app, bearer, "get_case_summary", json!({ "legal_case_id": foreign_id })).await;
    let missing_res = mcp_tool_call(app, bearer, "get_case_summary", json!({ "legal_case_id": 999_999_999 })).await;

    for res in [&sealed_res, &foreign_res, &missing_res] {
        res.assert_ok();
        assert_eq!(res.json()["result"]["isError"], json!(true));
    }
    assert_eq!(sealed_res.json(), missing_res.json(), "sealed must match missing");
    assert_eq!(foreign_res.json(), missing_res.json(), "foreign must match missing");
}

async fn assert_sealed_excluded_from_lists(app: &Application, bearer: &str, open_id: i64, sealed_id: i64) {
    let by_title = mcp_tool_call(app, bearer, "buscar_processos", json!({ "query": "Segredo Absoluto" })).await;
    by_title.assert_ok();
    assert_eq!(by_title.json()["result"]["structuredContent"]["found"], 0);

    let by_cnj = mcp_tool_call(
        app,
        bearer,
        "buscar_processos",
        json!({ "query": "0001234-56.2026.8.26.0100" }),
    )
    .await;
    by_cnj.assert_ok();
    assert_eq!(by_cnj.json()["result"]["structuredContent"]["found"], 0);

    let deadlines = mcp_tool_call(app, bearer, "listar_prazos_abertos", json!({ "days": 60 })).await;
    deadlines.assert_ok();
    let content: Value = deadlines.json()["result"]["structuredContent"].clone();
    assert_eq!(content["restricted_count"], 0);
    let ids: Vec<i64> = content["deadlines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["legal_case_id"].as_i64().unwrap())
        .collect();
    assert!(ids.contains(&open_id));
    assert!(!ids.contains(&sealed_id));
}

async fn assert_foreign_contact_hidden(app: &Application, bearer: &str) {
    let res = mcp_tool_call(app, bearer, "buscar_contatos", json!({ "query": "Outro Escritório" })).await;
    res.assert_ok();
    assert_eq!(res.json()["result"]["structuredContent"]["found"], 0);
}

async fn assert_sealed_case_id_not_audited(firm_id: i64, sealed_id: i64) -> laravel::Result<()> {
    let logs = ActivityLog::query()
        .filter(ActivityLog::firm_id.eq(firm_id) & ActivityLog::action.eq("mcp.tool_called"))
        .get()
        .await?;
    for log in logs {
        assert_ne!(
            log.metadata.get("legal_case_id").and_then(Value::as_i64),
            Some(sealed_id),
            "sealed legal_case_id must never be recorded in mcp.tool_called audit"
        );
    }
    Ok(())
}

#[laravel::test]
async fn mcp_buscar_documentos_uses_offline_lexical_search_without_llm(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    enable_mcp(firm.id, admin.id).await?;
    let (_, bearer) = issue_mcp_bearer(firm.id, &admin).await?;

    let open = create!(LegalCase::factory() { firm_id: firm.id, title: "Contrato Prestação Alpha" }).await?;
    let mut sealed = create!(LegalCase::factory() { firm_id: firm.id, title: "Segredo Alpha" }).await?;
    sealed.seal(admin.id).await?;

    insert_test_rag_chunk(firm.id, open.id, "Cláusula de rescisão antecipada Alpha").await?;
    insert_test_rag_chunk(firm.id, sealed.id, "Cláusula de rescisão sigilosa Alpha").await?;

    let res = mcp_tool_call(&app, &bearer, "buscar_documentos", json!({ "query": "rescisão Alpha" })).await;
    res.assert_ok();
    assert_eq!(res.json()["result"]["isError"], json!(false));
    let hits = res.json()["result"]["structuredContent"]["hits"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["legal_case_id"], open.id);
    Ok(())
}

async fn insert_test_rag_chunk(firm_id: i64, case_id: i64, content: &str) -> laravel::Result<()> {
    let encrypted = encrypt_string(content)?;
    let hash = "a".repeat(64);
    let zeros = format!("[{}]", vec!["0"; 1536].join(","));
    db::query!(
        "INSERT INTO rag_chunks (
            firm_id, source_type, source_id, chunk_index, legal_case_id,
            embedding_model, embedding_dimensions, content_hash, content_encrypted, embedding
         ) VALUES (
            {firm_id}, {SOURCE_LEGAL_CASE}, {case_id}, 0, {case_id},
            'fake-embedding', 1536, {hash}, {encrypted}, {zeros}::vector
         )"
    )
    .statement()
    .await?;
    Ok(())
}
