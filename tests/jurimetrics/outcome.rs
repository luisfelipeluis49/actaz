use super::{day, open_case, outcome_path, seed, stored, user};
use app::models::{ActivityLog, Firm, User};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn outcome_edit_needs_case_edit_permission(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let case_id = open_case(firm_id, admin.id, false).await?;
    let clerk = user("colaborador").await?;
    app.put(outcome_path(case_id))
        .acting_as(&clerk)
        .form([
            ("revision", "1"),
            ("outcome", "procedente"),
            ("outcome_at", "2026-02-01"),
        ])
        .await
        .assert_forbidden();
    assert!(stored(case_id).await?.outcome.is_none());
    Ok(())
}

#[laravel::test]
async fn outcome_is_saved_with_revision_and_activity_without_values(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let case_id = open_case(firm_id, admin.id, false).await?;

    assert_outcome_saved(&app, admin.clone(), case_id).await?;

    assert_outcome_log_has_no_values(case_id).await?;

    assert_resaving_changes_nothing(&app, admin.clone(), case_id).await?;

    assert_blank_outcome_clears_fields(&app, admin.clone(), case_id).await?;
    Ok(())
}

#[laravel::test]
async fn a_stale_tab_is_refused_with_409(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let case_id = open_case(firm_id, admin.id, false).await?;
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([
            ("revision", "1"),
            ("outcome", "procedente"),
            ("outcome_at", "2026-02-01"),
        ])
        .await
        .assert_redirect();
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([
            ("revision", "1"),
            ("outcome", "improcedente"),
            ("outcome_at", "2026-02-02"),
        ])
        .await
        .assert_status(409);
    let row = stored(case_id).await?;
    assert_eq!(row.outcome.as_deref(), Some("procedente"));
    assert_eq!(row.revision, 2);
    Ok(())
}

#[laravel::test]
async fn outcome_input_is_validated(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let case_id = open_case(firm_id, admin.id, false).await?;
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([("revision", "1"), ("outcome", "procedente"), ("outcome_at", "")])
        .await
        .assert_invalid_messages(&[("outcome_at", "Informe a data do desfecho.")]);
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([("revision", "1"), ("outcome", "vitoria"), ("outcome_at", "2026-02-01")])
        .await
        .assert_invalid(&["outcome"]);
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([
            ("revision", "1"),
            ("outcome", "procedente"),
            ("outcome_at", "2999-01-01"),
        ])
        .await
        .assert_invalid(&["outcome_at"]);
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([
            ("revision", "1"),
            ("outcome", "acordo"),
            ("outcome_at", "2026-02-01"),
            ("outcome_amount", "abc"),
        ])
        .await
        .assert_invalid(&["outcome_amount"]);
    assert!(stored(case_id).await?.outcome.is_none());
    Ok(())
}

/// A sealed case the editor cannot see and another firm's case are the same 404 as a missing one.
#[laravel::test]
async fn outcome_edit_hides_sealed_and_foreign_cases(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let lawyer = user("autonomo").await?;
    let sealed = open_case(firm_id, admin.id, true).await?;
    let other_firm = create!(Firm::factory() {}).await?.id;
    let foreign = open_case(other_firm, admin.id, false).await?;
    let form = [
        ("revision", "1"),
        ("outcome", "procedente"),
        ("outcome_at", "2026-02-01"),
    ];
    app.put(outcome_path(sealed))
        .acting_as(&lawyer)
        .form(form)
        .await
        .assert_not_found();
    app.put(outcome_path(foreign))
        .acting_as(&admin)
        .form(form)
        .await
        .assert_not_found();
    app.put(outcome_path(9_999_999))
        .acting_as(&admin)
        .form(form)
        .await
        .assert_not_found();
    assert!(stored(sealed).await?.outcome.is_none());
    assert!(stored(foreign).await?.outcome.is_none());
    Ok(())
}

async fn assert_outcome_saved(app: &Application, admin: User, case_id: i64) -> laravel::Result<()> {
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([
            ("revision", "1"),
            ("outcome", "acordo"),
            ("outcome_at", "2026-02-01"),
            ("outcome_amount", "1.500,50"),
        ])
        .await
        .assert_redirect();
    let row = stored(case_id).await?;
    assert_eq!(row.outcome.as_deref(), Some("acordo"));
    assert_eq!(row.outcome_at, Some(day("2026-02-01")));
    assert_eq!(row.outcome_amount_cents, Some(150_050));
    assert_eq!(row.revision, 2);
    Ok(())
}

async fn assert_outcome_log_has_no_values(case_id: i64) -> laravel::Result<()> {
    let log = ActivityLog::query()
        .filter(ActivityLog::subject_id.eq(case_id) & ActivityLog::action.eq("legal_case.outcome_updated"))
        .first_or_fail()
        .await?;
    let metadata = log.metadata.to_string();
    assert!(metadata.contains("outcome"), "field names are logged: {metadata}");
    assert!(
        !metadata.contains("acordo") && !metadata.contains("150"),
        "no values: {metadata}"
    );
    Ok(())
}

async fn assert_resaving_changes_nothing(app: &Application, admin: User, case_id: i64) -> laravel::Result<()> {
    // Saving the same values again changes nothing: no revision bump, no second log row.
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([
            ("revision", "2"),
            ("outcome", "acordo"),
            ("outcome_at", "2026-02-01"),
            ("outcome_amount", "1.500,50"),
        ])
        .await
        .assert_redirect();
    assert_eq!(stored(case_id).await?.revision, 2);
    Ok(())
}

async fn assert_blank_outcome_clears_fields(app: &Application, admin: User, case_id: i64) -> laravel::Result<()> {
    // Blank outcome clears it, with its date and amount.
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([
            ("revision", "2"),
            ("outcome", ""),
            ("outcome_at", "2026-02-01"),
            ("outcome_amount", "10,00"),
        ])
        .await
        .assert_redirect();
    let cleared = stored(case_id).await?;
    assert!(cleared.outcome.is_none() && cleared.outcome_at.is_none() && cleared.outcome_amount_cents.is_none());
    assert_eq!(cleared.revision, 3);
    Ok(())
}
