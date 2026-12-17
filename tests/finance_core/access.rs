use super::{PATH, account, category_id, grant_permission, member_id, setup};
use app::models::{Contact, Firm, LegalCase};
use app::services::{contact_merge, crm_retention, finance};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;
use serde_json::json;
use std::str::FromStr;

/// Rule 7: only administrators receive finance permissions by default; every route checks them and foreign ids return 404.
#[laravel::test]
async fn finance_permissions_and_cross_firm_ids_are_enforced(app: Application) -> laravel::Result<()> {
    let (firm, admin, autonomous, supervised, collaborator) = setup().await?;
    let account_id = account(firm.id, "Conta de RBAC", 0).await?;
    let category = category_id(firm.id, "honorarios_contratuais").await?;
    let member = member_id(firm.id, admin.id).await?;
    let entry_id = finance::create_entry(
        firm.id,
        finance::NewEntry {
            account_id,
            category_id: category,
            amount_cents: 100,
            direction: "entrada",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Teste RBAC",
            contact_id: None,
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    for user in [&autonomous, &supervised, &collaborator] {
        app.get(PATH).acting_as(user).await.assert_status(403);
        app.post(format!("{PATH}/contas"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.patch(format!("{PATH}/contas/{account_id}"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.post(format!("{PATH}/categorias"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.patch(format!("{PATH}/categorias/{category}"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.post(format!("{PATH}/lancamentos"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.post(format!("{PATH}/lancamentos/{entry_id}/estornos"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.post(format!("{PATH}/transferencias"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.patch(format!("{PATH}/configuracoes"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.get("/erp/financeiro/livro-caixa?from=2027-04&until=2027-04")
            .acting_as(user)
            .await
            .assert_status(403);
        app.get("/erp/financeiro/livro-caixa?from=bad&until=bad")
            .acting_as(user)
            .await
            .assert_status(403);
        app.get("/erp/financeiro/livro-caixa.csv?from=2027-04&until=2027-04")
            .acting_as(user)
            .await
            .assert_status(403);
        app.get("/erp/financeiro/livro-caixa.csv?from=bad&until=bad")
            .acting_as(user)
            .await
            .assert_status(403);
    }
    let other = Firm::factory().create().await?;
    let other_account = account(other.id, "Outra firma", 0).await?;
    let other_category = category_id(other.id, "aluguel").await?;
    let fee_category = category_id(other.id, "honorarios_contratuais").await?;
    let other_contact = create!(Contact::factory() { firm_id: other.id, name: "Contato externo" }).await?;
    let other_case = create!(LegalCase::factory() { firm_id: other.id, title: "Processo externo" }).await?;
    let other_member = query!(
        "INSERT INTO firm_user (firm_id, user_id, profile_id, active)
        SELECT {other.id}, {admin.id}, id, true FROM profiles WHERE name = 'Administrator' RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let other_entry = query!(
        "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents,
        direction, occurred_on, competence_month, description, created_by)
        VALUES ({other.id}, {other_account}, {fee_category}, 100, 'entrada', '2027-04-01',
            '2027-04-01', 'Outra firma', {other_member}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    app.patch(format!("{PATH}/contas/{other_account}"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(404);
    app.patch(format!("{PATH}/categorias/{other_category}"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/lancamentos/{other_entry}/estornos"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(404);
    // Cross-firm body references resolve before unrelated field validation.
    app.post(format!("{PATH}/lancamentos"))
        .acting_as(&admin)
        .json(json!({
            "account_id": other_account, "category_id": fee_category, "amount_brl": "1.23",
            "direction": "invalid", "occurred_on": "bad", "competence_month": "bad", "description": ""
        }))
        .await
        .assert_status(404);
    for target in [
        json!({"category_id": other_category}),
        json!({"contact_id": other_contact.id}),
        json!({"legal_case_id": other_case.id}),
    ] {
        let mut body = json!({
            "account_id": account_id,
            "category_id": category,
            "amount_brl": "1,00",
            "direction": "entrada",
            "occurred_on": "2027-04-01",
            "competence_month": "2027-04-01",
            "description": "Referência válida"
        });
        for (key, value) in target.as_object().unwrap() {
            body[key] = value.clone();
        }
        app.post(format!("{PATH}/lancamentos"))
            .acting_as(&admin)
            .json(body)
            .await
            .assert_status(404);
    }
    app.post(format!("{PATH}/lancamentos"))
        .acting_as(&admin)
        .json(json!({
            "account_id": "malformed", "category_id": other_category, "amount_brl": "bad",
            "direction": "invalid", "occurred_on": "bad", "competence_month": "bad", "description": ""
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/transferencias"))
        .acting_as(&admin)
        .json(json!({
            "from_account_id": other_account, "to_account_id": 1, "amount_brl": "1.23",
            "occurred_on": "bad", "competence_month": "bad", "description": ""
        }))
        .await
        .assert_status(404);
    let _ = firm;
    Ok(())
}

/// Rule 23: merging a CRM contact reassigns its finance link while preserving the append-only entry.
#[laravel::test]
async fn rule_23_contact_merge_moves_finance_entry_link(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let source = create!(Contact::factory() { firm_id: firm.id, name: "Contato origem" }).await?;
    let target = create!(Contact::factory() { firm_id: firm.id, name: "Contato destino" }).await?;
    let account_id = account(firm.id, "Conta CRM", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let entry_id = finance::create_entry(
        firm.id,
        finance::NewEntry {
            account_id,
            category_id: category_id(firm.id, "honorarios_contratuais").await?,
            amount_cents: 1500,
            direction: "entrada",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Vínculo CRM",
            contact_id: Some(source.id),
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    contact_merge::merge(&admin, firm.id, source.id, target.id).await?;
    let linked_contact =
        query!("SELECT contact_id FROM finance_entry_links WHERE firm_id = {firm.id} AND entry_id = {entry_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(linked_contact, target.id);
    assert_eq!(
        query!("SELECT count(*) FROM finance_entries WHERE firm_id = {firm.id} AND id = {entry_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        1
    );
    Ok(())
}

/// Rule 23 and LGPD art. 16, I: lead erasure waits for the shared financial retention date.
#[laravel::test]
async fn rule_23_erasing_lead_keeps_finance_entry_and_removes_link(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let lead = create!(Contact::factory() { firm_id: firm.id, name: "Lead para eliminar" }).await?;
    query!(
        "INSERT INTO opportunities(firm_id,contact_id,title,stage_id,status,lost_at,loss_reason)
        SELECT {firm.id},{lead.id},'Atendimento encerrado',id,kind,'2027-04-01 12:00+00','preco'
        FROM funnel_stages WHERE firm_id={firm.id} AND kind='lost' ORDER BY position LIMIT 1"
    )
    .insert()
    .await?;
    let account_id = account(firm.id, "Conta retenção", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let entry_id = finance::create_entry(
        firm.id,
        finance::NewEntry {
            account_id,
            category_id: category_id(firm.id, "honorarios_contratuais").await?,
            amount_cents: 2200,
            direction: "entrada",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Registro retido",
            contact_id: Some(lead.id),
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert!(!crm_retention::request_erasure(firm.id, lead.id, admin.id).await?);
    assert_eq!(
        crm_retention::sweep_firm(firm.id, Date::from_str("2033-01-01").unwrap()).await?,
        1
    );
    assert_eq!(
        query!("SELECT count(*) FROM finance_entries WHERE firm_id = {firm.id} AND id = {entry_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        1
    );
    assert_eq!(
        query!("SELECT count(*) FROM finance_entry_links WHERE firm_id = {firm.id} AND entry_id = {entry_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    Ok(())
}

/// Rule 7 and the sealed-case view policy: hidden linked cases return 404 on write and display no identifier on reads.
#[laravel::test]
async fn rule_7_finance_links_obey_sealed_case_visibility(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, supervised, _) = setup().await?;
    grant_permission(firm.id, supervised.id, "finance.view").await?;
    grant_permission(firm.id, supervised.id, "finance.manage").await?;
    let mut legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Título sigiloso de teste",
        case_number: "3000001-22.2027.8.26.0100",
    })
    .await?;
    legal_case.seal(admin.id).await?;
    let account_id = account(firm.id, "Conta sigilosa", 0).await?;
    let category = category_id(firm.id, "honorarios_contratuais").await?;
    let created = app
        .post("/erp/financeiro/lancamentos")
        .acting_as(&admin)
        .json(json!({
            "account_id": account_id,
            "category_id": category,
            "amount_brl": "12,34",
            "direction": "entrada",
            "occurred_on": "2027-04-01",
            "competence_month": "2027-04-01",
            "description": "Caso 3000001-22.2027.8.26.0100",
            "legal_case_id": legal_case.id
        }))
        .await;
    created.assert_redirect();
    assert_eq!(query!("SELECT count(*) FROM sealed_case_views WHERE firm_id = {firm.id} AND legal_case_id = {legal_case.id} AND user_id = {admin.id} AND surface = 'finance_entry_link'")
        .scalar::<i64>().await?.unwrap(), 1);

    // Make this administrator finance-only for the read assertion: no allow-list or global case visibility.
    query!("DELETE FROM case_members WHERE firm_id = {firm.id} AND legal_case_id = {legal_case.id} AND user_id = {admin.id}")
        .delete()
        .await?;
    query!("DELETE FROM profile_permission WHERE profile_id = (SELECT profile_id FROM firm_user WHERE firm_id = {firm.id} AND user_id = {admin.id})
        AND permission_id = (SELECT id FROM permissions WHERE key = 'law.cases.all.view')")
        .delete()
        .await?;

    let denied_link = app
        .post("/erp/financeiro/lancamentos")
        .acting_as(&supervised)
        .json(json!({
            "account_id": account_id,
            "category_id": category,
            "amount_brl": "1,00",
            "direction": "entrada",
            "occurred_on": "2027-04-02",
            "competence_month": "2027-04-01",
            "description": "Sem acesso",
            "legal_case_id": legal_case.id
        }))
        .await;
    denied_link.assert_status(404);

    for case_id in [legal_case.id, i64::MAX] {
        let malformed_payload = app
            .post("/erp/financeiro/lancamentos")
            .acting_as(&supervised)
            .json(json!({
                "account_id": account_id,
                "category_id": category,
                "amount_brl": "not money",
                "direction": "invalid",
                "occurred_on": "bad",
                "competence_month": "bad",
                "description": "",
                "legal_case_id": case_id
            }))
            .await;
        malformed_payload.assert_status(404);
    }

    let page = app.get(PATH).acting_as(&admin).await;
    page.assert_ok()
        .assert_inertia()
        .equals("entries.0.case_reference", "Processo restrito")
        .equals("entries.0.description", "Processo restrito")
        .missing("entries.0.legal_case_id");
    assert!(!page.text().contains("3000001-22.2027.8.26.0100"));
    assert!(!page.text().contains("Título sigiloso de teste"));
    let csv = app
        .get("/erp/financeiro/livro-caixa.csv?from=2027-04&until=2027-04")
        .acting_as(&admin)
        .await;
    csv.assert_ok();
    assert!(!csv.text().contains("3000001-22.2027.8.26.0100"));
    assert!(!csv.text().contains("Caso 3000001-22.2027.8.26.0100"));
    Ok(())
}
