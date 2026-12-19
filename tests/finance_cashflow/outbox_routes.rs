use super::{TITLES, account, contact, grant_permission, setup, title};
use crate::common::finance::category;
use app::models::{Firm, User};
use app::services::finance_collection;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

struct ForeignRecords {
    account_id: i64,
    title_id: i64,
    index_id: i64,
}

#[laravel::test]
async fn routes_hide_foreign_ids_and_enforce_view_manage_permissions(app: Application) -> laravel::Result<()> {
    let (firm, admin, supervised, collaborator) = setup().await?;
    grant_permission(firm.id, supervised.id, "finance.view").await?;
    let foreign = seed_foreign_firm(&admin).await?;
    assert_foreign_preview_hidden(&app, &admin, foreign.title_id).await;
    assert_foreign_index_hidden(&app, &admin, foreign.index_id).await;
    assert_foreign_reminders_and_charges_hidden(&app, &admin, foreign.title_id).await;
    assert_foreign_flow_hidden(&app, &admin, foreign.account_id).await;
    assert_view_only_is_forbidden(&app, &collaborator, &supervised).await;
    assert_manage_scoped_to_firm(&app, &firm, &supervised, foreign.title_id).await?;
    Ok(())
}

async fn seed_foreign_firm(admin: &User) -> laravel::Result<ForeignRecords> {
    let other = create!(Firm::factory() { name: "Outra firma cash flow", slug: "outra-firma-cash-flow" }).await?;
    query!("INSERT INTO firm_user(firm_id,user_id,profile_id,active) SELECT {other.id},{admin.id},id,true FROM profiles WHERE name='Administrator' RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let account_id = account(other.id, admin, "Conta estrangeira cash flow").await?;
    let foreign_contact = contact(other.id, "Contato estrangeiro", true, false).await?;
    let title_id = title(
        other.id,
        admin,
        "receber",
        category(other.id, "honorarios_contratuais").await?,
        10_000,
        "2027-03-01",
        Some(foreign_contact),
        None,
        "Título estrangeiro",
        None,
        None,
    )
    .await?;
    let index_id = finance_collection::save_index(other.id, None, "ipca", "2027-01-01", 0, admin.id).await?;
    Ok(ForeignRecords {
        account_id,
        title_id,
        index_id,
    })
}

async fn assert_foreign_preview_hidden(app: &Application, admin: &User, foreign_title: i64) {
    app.get(format!(
        "{TITLES}/{foreign_title}/encargos?principal_cents=100&paid_on=2027-03-01"
    ))
    .acting_as(admin)
    .await
    .assert_status(404);
}

async fn assert_foreign_index_hidden(app: &Application, admin: &User, foreign_index: i64) {
    app.post("/erp/financeiro/indices")
        .acting_as(admin)
        .json(json!({"id":foreign_index,"series":"ipca","month":"2027-01-01","rate_ppm":0}))
        .await
        .assert_status(404);
    app.post("/erp/financeiro/indices")
        .acting_as(admin)
        .json(json!({"id":foreign_index,"series":false,"month":false,"rate_ppm":{}}))
        .await
        .assert_status(404);
}

async fn assert_foreign_reminders_and_charges_hidden(app: &Application, admin: &User, foreign_title: i64) {
    app.post(format!("{TITLES}/{foreign_title}/lembretes"))
        .acting_as(admin)
        .json(json!({"offsets":[0],"channels":["email"],"timezone":"America/Sao_Paulo"}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{foreign_title}/lembretes"))
        .acting_as(admin)
        .json(json!({"offsets":"not-an-array","channels":null,"timezone":false}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{foreign_title}/encargos"))
        .acting_as(admin)
        .json(json!({"multa_bps":"not-an-integer"}))
        .await
        .assert_status(404);
}

async fn assert_foreign_flow_hidden(app: &Application, admin: &User, foreign_account: i64) {
    app.get(format!(
        "/erp/financeiro/fluxo-de-caixa?account_id={foreign_account}&from=invalid&until=invalid"
    ))
    .acting_as(admin)
    .await
    .assert_status(404);
}

async fn assert_view_only_is_forbidden(app: &Application, collaborator: &User, supervised: &User) {
    app.get("/erp/financeiro/fluxo-de-caixa")
        .acting_as(collaborator)
        .await
        .assert_status(403);
    app.post("/erp/financeiro/indices")
        .acting_as(supervised)
        .json(json!({"series":"ipca","month":"2027-01-01","rate_ppm":0}))
        .await
        .assert_status(403);
}

async fn assert_manage_scoped_to_firm(
    app: &Application,
    firm: &Firm,
    supervised: &User,
    foreign_title: i64,
) -> laravel::Result<()> {
    grant_permission(firm.id, supervised.id, "finance.manage").await?;
    app.post("/erp/financeiro/indices")
        .acting_as(supervised)
        .json(json!({"series":"ipca","month":"2027-01-01","rate_ppm":0}))
        .await
        .assert_status(403);
    app.post(format!("{TITLES}/{foreign_title}/encargos"))
        .acting_as(supervised)
        .json(json!({"multa_bps":0,"encargos_mode":"nenhum","contratual_monthly_bps":null,"confirm_warning":false}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{foreign_title}/lembretes"))
        .acting_as(supervised)
        .json(json!({"offsets":[0],"channels":["email"],"timezone":"America/Sao_Paulo"}))
        .await
        .assert_status(404);
    let indices_page = app.get("/erp/financeiro/indices").acting_as(supervised).await;
    indices_page.assert_ok().assert_inertia().equals("can_manage", false);
    Ok(())
}
