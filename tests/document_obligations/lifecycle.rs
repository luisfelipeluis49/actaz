use super::{DEFAULT_LEADS, add, date, fixture};
use app::models::document_obligation::RECURRENCE_MONTHLY;
use app::services::document_obligations::{self as ob, Closing, NewObligation};
use app::services::follow_ups::sao_paulo_date;
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::{ToSpan, civil};

// --- Lifecycle ------------------------------------------------------------------------------------------------------

#[laravel::test]
async fn renewal_creates_the_next_occurrence_without_drift(_: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
    let firm_id = fx.firm.id;
    let id = ob::create(
        firm_id,
        fx.admin.id,
        NewObligation {
            kind: "renovacao_contrato",
            title: "Aluguel do escritório",
            notes: None,
            legal_case_id: None,
            contact_id: None,
            vault_document_id: None,
            due_on: date("2028-01-31"),
            recurrence_kind: RECURRENCE_MONTHLY,
            recurrence_interval_days: None,
            recurrence_ends_on: None,
            lead_days: &DEFAULT_LEADS,
            responsible_user_id: None,
        },
    )
    .await?;

    let second = ob::close(firm_id, fx.admin.id, id, 1, Closing::Renovada, None, None)
        .await?
        .expect("a successor");
    let third = ob::close(firm_id, fx.admin.id, second, 1, Closing::Renovada, None, None)
        .await?
        .expect("a successor");
    let due = db::query!("SELECT due_on::text FROM document_obligations WHERE firm_id = {firm_id} AND id = {third}")
        .scalar::<String>()
        .await?;
    assert_eq!(due.as_deref(), Some("2028-03-31"));
    Ok(())
}

#[laravel::test]
async fn one_off_renewal_needs_a_date_and_terminal_replays_are_rejected(_: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
    let firm_id = fx.firm.id;
    let id = add(
        firm_id,
        &fx.admin,
        "Renovar contrato de parceria",
        "2027-03-10",
        None,
        None,
    )
    .await?;

    assert!(
        ob::close(firm_id, fx.admin.id, id, 1, Closing::Renovada, None, None)
            .await
            .is_err()
    );
    assert!(
        ob::close(
            firm_id,
            fx.admin.id,
            id,
            1,
            Closing::Renovada,
            None,
            Some(date("2028-03-10"))
        )
        .await
        .is_ok()
    );
    // A replay on a closed row is rejected, not applied twice.
    assert!(
        ob::close(firm_id, fx.admin.id, id, 2, Closing::Cumprida, None, None)
            .await
            .is_err()
    );
    Ok(())
}

/// Stale revisions are refused, and so is a cancel without a reason.
async fn assert_stale_or_unreasoned_close_refused(firm_id: i64, admin_id: i64, id: i64) {
    assert!(
        ob::close(firm_id, admin_id, id, 99, Closing::Cumprida, None, None)
            .await
            .is_err(),
        "stale revision"
    );
    assert!(
        ob::close(firm_id, admin_id, id, 1, Closing::Cancelada, None, None)
            .await
            .is_err(),
        "cancel needs a reason"
    );
}

/// Snoozes stay within the allowed window, need a reason, and must carry the current revision.
async fn assert_snooze_bounds(firm_id: i64, admin_id: i64, id: i64) -> laravel::Result<()> {
    let today = sao_paulo_date(laravel::now().timestamp())?;
    let too_far = today.checked_add(15_i64.days()).expect("date");
    assert!(
        ob::snooze(firm_id, admin_id, id, 2, too_far, "Aguardando cartório")
            .await
            .is_err()
    );
    assert!(
        ob::snooze(
            firm_id,
            admin_id,
            id,
            2,
            today.checked_add(3_i64.days()).expect("date"),
            ""
        )
        .await
        .is_err()
    );
    assert!(
        ob::snooze(
            firm_id,
            admin_id,
            id,
            2,
            today.checked_add(3_i64.days()).expect("date"),
            "Aguardando cartório"
        )
        .await
        .is_ok()
    );
    assert_stale_snooze_refused(firm_id, admin_id, id, today).await
}

/// A snooze with a stale revision is refused.
async fn assert_stale_snooze_refused(firm_id: i64, admin_id: i64, id: i64, today: civil::Date) -> laravel::Result<()> {
    assert!(
        ob::snooze(
            firm_id,
            admin_id,
            id,
            2,
            today.checked_add(3_i64.days()).expect("date"),
            "x"
        )
        .await
        .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn stale_tabs_and_snooze_bounds_are_enforced(_: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
    let firm_id = fx.firm.id;
    let id = add(firm_id, &fx.admin, "Certidão de regularidade", "2027-03-10", None, None).await?;

    assert_stale_or_unreasoned_close_refused(firm_id, fx.admin.id, id).await;
    assert!(
        ob::reassign(firm_id, fx.admin.id, id, 1, fx.colaborador.id)
            .await
            .is_ok()
    );
    assert_snooze_bounds(firm_id, fx.admin.id, id).await
}
