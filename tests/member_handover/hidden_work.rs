//! Cases that the administrator, or the successor, may not see.

use app::models::{CaseMember, Deadline, User};
use laravel::db;
use laravel::testing::prelude::*;

use super::{World, case_of, deadline_of, world};
use crate::common::members::member_with_permissions;

/// A sealed case of the leaver with one deadline.
async fn sealed_work(w: &World) -> laravel::Result<Deadline> {
    let mut sealed = case_of(&w.firm, &w.leaver).await?;
    let deadline = deadline_of(&sealed, &w.leaver).await?;
    sealed.seal(w.leaver.id).await?;
    Ok(deadline)
}

/// Manages the team and the cases, but sees no sealed case.
async fn manager(w: &World) -> laravel::Result<User> {
    member_with_permissions(&w.firm, &["equipe.gerir", "law.cases.view", "law.cases.manage"]).await
}

async fn assignee(deadline: &Deadline) -> laravel::Result<Option<i64>> {
    Ok(Deadline::find_or_fail(deadline.id).await?.assignee_id)
}

/// The numbers do not give the sealed case away, and its deadline still gets a person who may see it.
#[laravel::test]
async fn a_hidden_case_is_not_counted_and_not_lost(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let hidden = sealed_work(&w).await?;
    let manager = manager(&w).await?;
    w.open_work(&app, &manager)
        .await
        .assert_ok()
        .assert_json_path("counts.cases", 1)
        .assert_json_path("counts.deadlines", 1)
        .assert_json_path("sees_all_cases", false);
    w.open_work(&app, &w.admin)
        .await
        .assert_json_path("counts.cases", 2)
        .assert_json_path("counts.deadlines", 2);

    w.remove(&app, &manager, &w.all_to(&w.lawyer))
        .await
        .assert_redirect_to("/adm/users");
    assert_eq!(
        assignee(&hidden).await?,
        Some(w.admin.id),
        "the only one who may see it"
    );
    let logged =
        db::query!("SELECT metadata->'handed_over'->>'deadlines' FROM activity_log WHERE action = 'firm_user.removed'")
            .scalar::<String>()
            .await?;
    assert_eq!(
        logged.as_deref(),
        Some("1"),
        "the log of the removal does not tell either"
    );
    Ok(())
}

/// People on the list of the case come before the administrators.
#[laravel::test]
async fn a_hidden_deadline_goes_first_to_somebody_on_the_list_of_the_case(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let hidden = sealed_work(&w).await?;
    CaseMember::add(w.firm.id, hidden.legal_case_id, w.lawyer.id, None).await?;
    w.remove(&app, &manager(&w).await?, &w.all_to(&w.lawyer))
        .await
        .assert_redirect_to("/adm/users");
    assert_eq!(assignee(&hidden).await?, Some(w.lawyer.id));
    Ok(())
}

/// A hand-over is no way into a sealed case.
#[laravel::test]
async fn a_successor_without_access_is_refused(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let sealed = sealed_work(&w).await?;
    w.remove(&app, &w.admin, &w.all_to(&w.lawyer))
        .await
        .assert_invalid(&["cases"]);
    assert!(w.still_a_member().await?);
    assert!(!CaseMember::is_member(sealed.legal_case_id, w.lawyer.id).await?);

    CaseMember::add(w.firm.id, sealed.legal_case_id, w.lawyer.id, Some(w.admin.id)).await?;
    w.remove(&app, &w.admin, &w.all_to(&w.lawyer))
        .await
        .assert_redirect_to("/adm/users");
    assert_eq!(assignee(&sealed).await?, Some(w.lawyer.id));
    Ok(())
}
