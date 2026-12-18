use super::{TITLES, account, contact, date, grant_permission, setup, title};
use crate::common::finance::{category, member_id};
use app::models::{Firm, LegalCase, User};
use app::services::{finance, finance_collection};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

#[laravel::test]
async fn aging_uses_sao_paulo_date_buckets_and_masks_sealed_cases(app: Application) -> laravel::Result<()> {
    let (firm, admin, supervised, _) = setup().await?;
    grant_permission(firm.id, supervised.id, "finance.view").await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let contact_id = contact(firm.id, "Cliente aging", true, false).await?;
    let (due_today, due_31) = seed_recent_receivables(&firm, &admin, fees, contact_id).await?;
    let (due_61, due_91) = seed_older_receivables(&firm, &admin, fees, contact_id).await?;
    app.travel_to("2027-03-10T02:59:59Z".parse::<Timestamp>()?);
    assert_today_is_sao_paulo_date(&app, &admin).await;
    app.travel_to("2027-03-10T03:00:00Z".parse::<Timestamp>()?);
    let page = app.get("/erp/financeiro/inadimplencia").acting_as(&admin).await;
    let inertia = page.assert_ok().assert_inertia();
    inertia.equals("today", "2027-03-10");
    let partial_contactless = seed_partial_contactless_payment(&firm, &admin, fees).await?;
    assert_bucket_per_title(&firm, [due_today, due_31, due_61, due_91], partial_contactless).await?;
    assert_unlinked_total(&app, &admin).await;
    let case_number = "4000001-11.2027.8.26.0100";
    let (hidden_case, hidden_id) = seed_sealed_receivable(&firm, &admin, fees, case_number).await?;
    assert_sealed_writes_rejected(&app, &firm, &supervised, hidden_case, hidden_id).await?;
    assert_sealed_page_masked(&app, &firm, &supervised, hidden_id, case_number).await
}

async fn receivable_title(
    firm: &Firm,
    admin: &User,
    fees: i64,
    amount_cents: i64,
    due_on: &str,
    contact_id: Option<i64>,
    description: &str,
) -> laravel::Result<i64> {
    title(
        firm.id,
        admin,
        "receber",
        fees,
        amount_cents,
        due_on,
        contact_id,
        None,
        description,
        None,
        None,
    )
    .await
}

async fn seed_recent_receivables(firm: &Firm, admin: &User, fees: i64, contact_id: i64) -> laravel::Result<(i64, i64)> {
    let due_today = receivable_title(
        firm,
        admin,
        fees,
        100,
        "2027-03-09",
        Some(contact_id),
        "Fatura dia anterior",
    )
    .await?;
    let due_31 = receivable_title(firm, admin, fees, 200, "2027-02-07", Some(contact_id), "Fatura 31").await?;
    Ok((due_today, due_31))
}

async fn seed_older_receivables(firm: &Firm, admin: &User, fees: i64, contact_id: i64) -> laravel::Result<(i64, i64)> {
    let due_61 = receivable_title(firm, admin, fees, 300, "2027-01-08", Some(contact_id), "Fatura 61").await?;
    let due_91 = receivable_title(firm, admin, fees, 400, "2026-12-09", Some(contact_id), "Fatura 91").await?;
    Ok((due_61, due_91))
}

async fn assert_today_is_sao_paulo_date(app: &Application, admin: &User) {
    let before_midnight = app.get("/erp/financeiro/inadimplencia").acting_as(admin).await;
    before_midnight
        .assert_ok()
        .assert_inertia()
        .equals("today", "2027-03-09");
}

async fn seed_partial_contactless_payment(firm: &Firm, admin: &User, fees: i64) -> laravel::Result<i64> {
    let partial_contactless = receivable_title(
        firm,
        admin,
        fees,
        600,
        "2027-03-01",
        None,
        "Parcial sem cliente vinculado",
    )
    .await?;
    let account_id = account(firm.id, admin, "Conta aging parcial").await?;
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
    Ok(partial_contactless)
}

async fn assert_bucket_per_title(firm: &Firm, ids: [i64; 4], partial_contactless: i64) -> laravel::Result<()> {
    let [due_today, due_31, due_61, due_91] = ids;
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
    Ok(())
}

async fn assert_unlinked_total(app: &Application, admin: &User) {
    let with_unlinked = app.get("/erp/financeiro/inadimplencia").acting_as(admin).await;
    assert_eq!(
        with_unlinked.assert_ok().assert_inertia().page().props["totals"]["1–30"],
        "500"
    );
}

async fn seed_sealed_receivable(
    firm: &Firm,
    admin: &User,
    fees: i64,
    case_number: &str,
) -> laravel::Result<(i64, i64)> {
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
        admin,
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
    Ok((hidden.id, hidden_id))
}

async fn assert_sealed_writes_rejected(
    app: &Application,
    firm: &Firm,
    supervised: &User,
    hidden_case: i64,
    hidden_id: i64,
) -> laravel::Result<()> {
    query!(
        "DELETE FROM case_members WHERE firm_id={firm.id} AND legal_case_id={hidden_case} AND user_id={supervised.id}"
    )
    .delete()
    .await?;
    grant_permission(firm.id, supervised.id, "finance.manage").await?;
    app.post(format!("{TITLES}/{hidden_id}/encargos"))
        .acting_as(supervised)
        .json(json!({"multa_bps":0,"encargos_mode":"nenhum","contratual_monthly_bps":null,"confirm_warning":false}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{hidden_id}/lembretes"))
        .acting_as(supervised)
        .json(json!({"offsets":[0],"channels":["email"],"timezone":"America/Sao_Paulo"}))
        .await
        .assert_status(404);
    Ok(())
}

async fn assert_sealed_page_masked(
    app: &Application,
    firm: &Firm,
    supervised: &User,
    hidden_id: i64,
    case_number: &str,
) -> laravel::Result<()> {
    let restricted = app.get("/erp/financeiro/inadimplencia").acting_as(supervised).await;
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
