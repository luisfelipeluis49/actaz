use super::{account, contact, setup, title};
use crate::common::finance::{category, member_id};
use app::jobs::SweepCollectionReminders;
use app::models::{Firm, User};
use app::services::{finance, finance_collection};
use laravel::db::query;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

#[laravel::test]
async fn undoing_a_full_settlement_reactivates_future_unsent_reminders(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let title_id = seed_reopenable_title(&firm, &admin, fees).await?;
    settle_in_full(&firm, &admin, title_id).await?;
    assert_eq!(
        query!("SELECT active FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<bool>()
            .await?,
        Some(false)
    );
    undo_settlement(&firm, &admin, title_id).await?;
    assert_reopened_and_silent(&app, &firm, title_id).await?;
    Ok(())
}

async fn seed_reopenable_title(firm: &Firm, admin: &User, fees: i64) -> laravel::Result<i64> {
    let contact_id = contact(firm.id, "Cliente que reabriu", true, false).await?;
    let title_id = title(
        firm.id,
        admin,
        "receber",
        fees,
        10_000,
        "2027-03-20",
        Some(contact_id),
        None,
        "Título reaberto",
        None,
        Some(account(firm.id, admin, "Conta reabertura").await?),
    )
    .await?;
    let channels = vec!["email".to_owned()];
    finance_collection::save_reminders(firm.id, title_id, &[30], &channels, "America/Sao_Paulo", admin.id).await?;
    Ok(title_id)
}

async fn settle_in_full(firm: &Firm, admin: &User, title_id: i64) -> laravel::Result<()> {
    let account_id = account(firm.id, admin, "Conta baixa reabertura").await?;
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 10_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-10",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

async fn undo_settlement(firm: &Firm, admin: &User, title_id: i64) -> laravel::Result<()> {
    let settlement_id =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    finance::undo_title_settlement(
        firm.id,
        settlement_id,
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-03-11",
    )
    .await?;
    Ok(())
}

async fn assert_reopened_and_silent(app: &Application, firm: &Firm, title_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );
    assert_eq!(
        query!("SELECT active FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<bool>()
            .await?,
        Some(true)
    );
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    Ok(())
}
