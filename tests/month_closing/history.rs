use super::{Office, june, office, status_of};
use app::models::ActivityLog;
use app::services::month_closing;
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::testing::prelude::*;

const PREVIOUS_KEY: &str = "test-only-old-key-for-closing-51";
const REASON: &str = "Nota de junho lançada com valor errado";

async fn logged(action: &str) -> laravel::Result<Vec<ActivityLog>> {
    ActivityLog::query()
        .filter(ActivityLog::action.eq(action))
        .order_by(ActivityLog::id.asc())
        .get()
        .await
}

async fn reopen(office: &Office, reason: &str) -> laravel::Result<()> {
    month_closing::reopen(office.firm.id, office.admin.id, june(), reason).await
}

#[laravel::test]
async fn reopening_needs_a_reason_and_both_acts_stay_in_the_history(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    assert_eq!(status_of(reopen(&office, REASON).await), 422, "June is open");
    office.close_june().await?;
    let seen = month_closing::review(office.firm.id, june()).await?.digest;
    let twice = month_closing::close(office.firm.id, office.admin.id, june(), &seen).await;
    assert_eq!(status_of(twice), 422);
    assert_eq!(status_of(reopen(&office, "  ").await), 422);
    assert_eq!(status_of(reopen(&office, &"a".repeat(501)).await), 422);

    reopen(&office, REASON).await?;
    office.rent(700, "2027-06-15", "2027-06-01").await?;
    office.close_june().await?;

    let history = month_closing::history(office.firm.id).await?;
    let reasons: Vec<_> = history.iter().map(|row| row.reopen_reason.as_deref()).collect();
    assert_eq!(reasons, [None, Some(REASON)], "the newest first");
    assert_eq!(history[1].closed_by.as_deref(), Some(office.admin.name.as_str()));
    assert_eq!(history[1].reopened_by.as_deref(), Some(office.admin.name.as_str()));
    for (action, times) in [("finance.month.closed", 2), ("finance.month.reopened", 1)] {
        let rows = logged(action).await?;
        assert_eq!(rows.len(), times, "{action}");
        assert_eq!(rows[0].user_id, Some(office.admin.id));
        assert_eq!(
            rows[0].metadata,
            serde_json::json!({"period":"2027-06"}),
            "never the reason"
        );
    }
    Ok(())
}

#[laravel::test]
async fn a_month_that_has_not_ended_stays_open(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let october = laravel::time::civil::date(2027, 10, 1);
    let seen = month_closing::review(office.firm.id, october).await?.digest;
    let closed = month_closing::close(office.firm.id, office.admin.id, october, &seen).await;
    assert_eq!(status_of(closed), 422);
    Ok(())
}

#[laravel::test]
async fn the_history_cannot_be_rewritten(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    office.close_june().await?;
    let firm = office.firm.id;
    let moved = query!("UPDATE finance_month_closures SET month='2027-05-01' WHERE firm_id={firm}");
    assert!(moved.update().await.is_err());
    let deleted = query!("DELETE FROM finance_month_closures WHERE firm_id={firm}");
    assert!(deleted.delete().await.is_err());
    reopen(&office, REASON).await?;
    let closed_again =
        query!("UPDATE finance_month_closures SET reopened_at=NULL,reopen_reason_encrypted=NULL WHERE firm_id={firm}");
    assert!(closed_again.update().await.is_err());
    let other_reason = query!("UPDATE finance_month_closures SET reopen_reason_encrypted='x' WHERE firm_id={firm}");
    assert!(other_reason.update().await.is_err());
    Ok(())
}

#[laravel::test]
async fn removing_a_member_keeps_the_acts_under_a_pseudonym(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    office.close_june().await?;
    reopen(&office, REASON).await?;
    let (firm, admin) = (office.firm.id, office.admin.id);
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.erasure', 'on', true)")
            .statement()
            .await?;
        month_closing::pseudonymize_member_in(firm, admin, "Membro removido 1").await
    })
    .await?;
    let row = &month_closing::history(firm).await?[0];
    assert_eq!(row.closed_by.as_deref(), Some("Membro removido 1"));
    assert_eq!(row.reopened_by.as_deref(), Some("Membro removido 1"));
    assert_eq!(row.reopen_reason.as_deref(), Some(REASON));
    Ok(())
}

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

#[laravel::test(app = app_with_previous_key)]
async fn the_reason_is_encrypted_and_follows_the_rotation_of_the_key(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    office.close_june().await?;
    let (firm, admin) = (office.firm.id, office.admin.id);
    let old = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?.encrypt_string(REASON)?;
    query!("UPDATE finance_month_closures SET reopened_at=now(),reopened_by_user_id={admin},reopen_reason_encrypted={old} WHERE firm_id={firm}")
        .update()
        .await?;
    app.command("sealed:rotate-keys").await.assert_successful();
    let stored = query!("SELECT reopen_reason_encrypted FROM finance_month_closures WHERE firm_id={firm}")
        .scalar::<Encrypted<String>>()
        .await?
        .expect("the reason");
    assert_eq!(stored.as_str(), REASON);
    assert!(!stored.uses_previous_key());
    Ok(())
}
