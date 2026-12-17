use super::{TITLES, account, contact, date, entry, grant_permission, setup, title};
use crate::common::finance::{category, member_id};
use app::models::LegalCase;
use app::services::{finance, finance_collection};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

#[laravel::test]
async fn cash_flow_separates_realized_projected_overdue_and_excluded_entries(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}")
        .update()
        .await?;
    let account_a = account(firm.id, &admin, "Conta principal").await?;
    let account_b = account(firm.id, &admin, "Conta secundária").await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let expenses = category(firm.id, "aluguel").await?;
    let personal = category(firm.id, "despesa_pessoal").await?;
    let third_party = category(firm.id, "valores_terceiros").await?;

    entry(firm.id, &admin, account_a, fees, 10_000, "entrada", "2027-03-02").await?;
    entry(firm.id, &admin, account_a, expenses, 1_000, "saida", "2027-03-03").await?;
    let personal_entry = entry(firm.id, &admin, account_a, personal, 10_000, "saida", "2027-03-04").await?;
    finance::reverse_entry(
        firm.id,
        personal_entry,
        "Estorno de despesa pessoal",
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-03-04",
    )
    .await?;
    let created_by = member_id(firm.id, admin.id).await?;
    let passivo_description = laravel::crypt::encrypt_string("Passivo")?;
    query!("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by)
        VALUES({firm.id},{account_a},{third_party},500,'entrada','2027-03-05','2027-03-01',{passivo_description},{created_by})")
        .insert().await?;
    finance::transfer(
        firm.id,
        finance::NewTransfer {
            from_account: account_a,
            to_account: account_b,
            amount_cents: 200,
            occurred_on: "2027-03-06",
            competence_month: "2027-03-01",
            description: "Transferência interna",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;

    let overdue = title(
        firm.id,
        &admin,
        "receber",
        fees,
        3_000,
        "2027-03-01",
        None,
        None,
        "Vencido",
        None,
        Some(account_a),
    )
    .await?;
    let projected = title(
        firm.id,
        &admin,
        "receber",
        fees,
        5_000,
        "2027-03-15",
        None,
        None,
        "A receber",
        None,
        Some(account_a),
    )
    .await?;
    let payable = title(
        firm.id,
        &admin,
        "pagar",
        expenses,
        1_000,
        "2027-03-20",
        None,
        None,
        "A pagar",
        None,
        Some(account_a),
    )
    .await?;
    finance::settle_title(
        firm.id,
        projected,
        finance::NewSettlement {
            account_id: account_a,
            principal_cents: 1_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-02-20",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;

    let rows = finance_collection::cash_flow(firm.id, "2027-03-01", "2027-03-31", "day", None).await?;
    let realized = rows
        .iter()
        .find(|row| row.period == "2027-03-02" && row.bucket == "Realizado")
        .unwrap();
    assert_eq!(realized.realized_in_cents, "10000");
    let personal_row = rows
        .iter()
        .find(|row| row.period == "2027-03-04" && row.bucket == "Pessoal")
        .unwrap();
    assert_eq!(personal_row.personal_expense_cents, "0");
    let overdue_row = rows.iter().find(|row| row.bucket == "Vencidos").unwrap();
    assert_eq!(overdue_row.projected_in_cents, "3000");
    assert!(
        !rows
            .iter()
            .any(|row| row.period == "2027-03-05" || row.period == "2027-03-06")
    );
    let future_in = rows
        .iter()
        .find(|row| row.period == "2027-03-15" && row.bucket == "Projetado")
        .unwrap();
    assert_eq!(future_in.projected_in_cents, "4000");
    let future_out = rows
        .iter()
        .find(|row| row.period == "2027-03-20" && row.bucket == "Projetado")
        .unwrap();
    assert_eq!(future_out.projected_out_cents, "1000");
    assert_eq!(rows.last().unwrap().running_balance_cents, "16000");
    assert_eq!(
        finance_collection::cash_flow(firm.id, "2027-03-01", "2027-03-31", "week", None).await?[0].period,
        "Vencidos"
    );
    assert!(
        finance_collection::cash_flow(firm.id, "2027-03-01", "2027-03-31", "week", None)
            .await?
            .iter()
            .any(|row| row.period == "2027-03-01")
    );
    assert!(
        finance_collection::cash_flow(firm.id, "2027-03-01", "2027-03-31", "month", None)
            .await?
            .iter()
            .any(|row| row.period == "2027-03")
    );
    let account_rows =
        finance_collection::cash_flow(firm.id, "2027-03-01", "2027-03-31", "day", Some(account_a)).await?;
    assert!(
        account_rows
            .iter()
            .any(|row| row.period == "2027-03-15" && row.projected_in_cents == "4000")
    );
    assert!(!account_rows.iter().any(|row| row.period == "2027-03-06"));
    assert_eq!(overdue, overdue);
    assert_eq!(payable, payable);
    Ok(())
}

#[laravel::test]
async fn aging_uses_sao_paulo_date_buckets_and_masks_sealed_cases(app: Application) -> laravel::Result<()> {
    let (firm, admin, supervised, _) = setup().await?;
    grant_permission(firm.id, supervised.id, "finance.view").await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let contact_id = contact(firm.id, "Cliente aging", true, false).await?;
    let due_today = title(
        firm.id,
        &admin,
        "receber",
        fees,
        100,
        "2027-03-09",
        Some(contact_id),
        None,
        "Fatura dia anterior",
        None,
        None,
    )
    .await?;
    let due_31 = title(
        firm.id,
        &admin,
        "receber",
        fees,
        200,
        "2027-02-07",
        Some(contact_id),
        None,
        "Fatura 31",
        None,
        None,
    )
    .await?;
    let due_61 = title(
        firm.id,
        &admin,
        "receber",
        fees,
        300,
        "2027-01-08",
        Some(contact_id),
        None,
        "Fatura 61",
        None,
        None,
    )
    .await?;
    let due_91 = title(
        firm.id,
        &admin,
        "receber",
        fees,
        400,
        "2026-12-09",
        Some(contact_id),
        None,
        "Fatura 91",
        None,
        None,
    )
    .await?;
    app.travel_to("2027-03-10T02:59:59Z".parse::<Timestamp>()?);
    let before_midnight = app.get("/erp/financeiro/inadimplencia").acting_as(&admin).await;
    before_midnight
        .assert_ok()
        .assert_inertia()
        .equals("today", "2027-03-09");

    app.travel_to("2027-03-10T03:00:00Z".parse::<Timestamp>()?);
    let page = app.get("/erp/financeiro/inadimplencia").acting_as(&admin).await;
    let inertia = page.assert_ok().assert_inertia();
    inertia.equals("today", "2027-03-10");
    let partial_contactless = title(
        firm.id,
        &admin,
        "receber",
        fees,
        600,
        "2027-03-01",
        None,
        None,
        "Parcial sem cliente vinculado",
        None,
        None,
    )
    .await?;
    let account_id = account(firm.id, &admin, "Conta aging parcial").await?;
    finance::settle_title(
        firm.id,
        partial_contactless,
        finance::NewSettlement {
            account_id,
            principal_cents: 200,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-02",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let rows = finance_collection::aging(firm.id, date("2027-03-10")).await?;
    assert_eq!(
        rows.iter().find(|row| row.title_id == Some(due_today)).unwrap().bucket,
        "1–30"
    );
    assert_eq!(
        rows.iter().find(|row| row.title_id == Some(due_31)).unwrap().bucket,
        "31–60"
    );
    assert_eq!(
        rows.iter().find(|row| row.title_id == Some(due_61)).unwrap().bucket,
        "61–90"
    );
    assert_eq!(
        rows.iter().find(|row| row.title_id == Some(due_91)).unwrap().bucket,
        ">90"
    );
    let contactless = rows
        .iter()
        .find(|row| row.title_id == Some(partial_contactless))
        .unwrap();
    assert_eq!(contactless.client_name.as_deref(), Some("Sem cliente vinculado"));
    assert_eq!(contactless.outstanding_cents, "400");
    let with_unlinked = app.get("/erp/financeiro/inadimplencia").acting_as(&admin).await;
    assert_eq!(
        with_unlinked.assert_ok().assert_inertia().page().props["totals"]["1–30"],
        "500"
    );

    let case_number = "4000001-11.2027.8.26.0100";
    let mut hidden = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Demanda sigilosa",
        case_number: Some(case_number.to_owned()),
        subject: Some("Assunto sigiloso".to_owned()),
        opposing_party: Some("Parte contrária sigilosa".to_owned()),
    })
    .await?;
    hidden.seal(admin.id).await?;
    let hidden_contact = contact(firm.id, "Cliente Confidencial", true, false).await?;
    let hidden_id = title(
        firm.id,
        &admin,
        "receber",
        fees,
        500,
        "2027-03-01",
        Some(hidden_contact),
        Some(hidden.id),
        "Descrição sigilosa",
        Some(case_number),
        None,
    )
    .await?;
    query!(
        "DELETE FROM case_members WHERE firm_id={firm.id} AND legal_case_id={hidden.id} AND user_id={supervised.id}"
    )
    .delete()
    .await?;
    grant_permission(firm.id, supervised.id, "finance.manage").await?;
    app.post(format!("{TITLES}/{hidden_id}/encargos"))
        .acting_as(&supervised)
        .json(json!({"multa_bps":0,"encargos_mode":"nenhum","contratual_monthly_bps":null,"confirm_warning":false}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{hidden_id}/lembretes"))
        .acting_as(&supervised)
        .json(json!({"offsets":[0],"channels":["email"],"timezone":"America/Sao_Paulo"}))
        .await
        .assert_status(404);
    let restricted = app.get("/erp/financeiro/inadimplencia").acting_as(&supervised).await;
    let restricted_page = restricted.assert_ok().assert_inertia();
    assert!(restricted.text().contains("Processo restrito"));
    assert!(!restricted.text().contains(case_number));
    assert!(!restricted.text().contains("Parte contrária sigilosa"));
    assert!(!restricted.text().contains("Cliente Confidencial"));
    let masked = restricted_page.page().props["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["description"] == "Processo restrito")
        .unwrap();
    assert!(masked.get("title_id").is_none());
    assert!(masked.get("contact_id").is_none());
    assert!(masked.get("legal_case_id").is_none());
    assert!(
        finance_collection::aging(firm.id, date("2027-03-10"))
            .await?
            .iter()
            .any(|row| row.title_id == Some(hidden_id))
    );
    Ok(())
}

#[laravel::test]
async fn cash_flow_http_limits_export_parity_and_sensitive_page_headers(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let account_id = account(firm.id, &admin, "Conta paridade fluxo").await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    entry(firm.id, &admin, account_id, fees, 12_345, "entrada", "2027-03-10").await?;

    app.get("/erp/financeiro/fluxo-de-caixa?from=2026-03-09&until=2027-03-10")
        .acting_as(&admin)
        .await
        .assert_redirect();
    app.get("/erp/financeiro/fluxo-de-caixa?from=2027-03-10&until=2028-03-11")
        .acting_as(&admin)
        .await
        .assert_redirect();
    app.get("/erp/financeiro/fluxo-de-caixa?from=2026-03-10&until=2028-03-10")
        .acting_as(&admin)
        .await
        .assert_ok();

    let path =
        format!("/erp/financeiro/fluxo-de-caixa?from=2027-03-10&until=2027-03-10&grouping=day&account_id={account_id}");
    let page_response = app.get(&path).acting_as(&admin).await;
    page_response
        .assert_ok()
        .assert_header("cache-control", "private, no-store");
    let page = page_response.assert_inertia();
    assert!(page.page().encrypt_history);
    assert_eq!(page.page().props["rows"][0]["realized_in_cents"], "12345");
    assert_eq!(page.page().props["rows"][0]["period"], "2027-03-10");

    let csv = app
        .get(format!(
            "/erp/financeiro/fluxo-de-caixa.csv?from=2027-03-10&until=2027-03-10&grouping=day&account_id={account_id}"
        ))
        .acting_as(&admin)
        .await;
    csv.assert_ok().assert_download("fluxo-de-caixa.csv");
    assert!(csv.text().contains("\"2027-03-10\",\"Realizado\",12345,0,0,0,0,12345"));

    for path in ["/erp/financeiro/inadimplencia", "/erp/financeiro/indices"] {
        let response = app.get(path).acting_as(&admin).await;
        response.assert_ok().assert_header("cache-control", "private, no-store");
        assert!(response.assert_inertia().page().encrypt_history);
    }
    Ok(())
}
