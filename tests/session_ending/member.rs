use app::models::{Firm, FirmUser, Profile};
use app::services::{member_removal, user_lifecycle};
use laravel::model::create;
use laravel::testing::prelude::*;

use super::{
    assert_signed_in, assert_signed_out, default_sessions, only_remember_cookie, sign_in, stored_sessions, user,
};

async fn membership() -> laravel::Result<FirmUser> {
    let user = user().await?;
    Ok(FirmUser::active_for_user(user.id).await?.expect("active membership"))
}

#[laravel::test(app = default_sessions)]
async fn a_suspension_ends_the_session_and_the_remember_cookie(app: Application) -> laravel::Result<()> {
    let login = sign_in(&app, true).await;
    let member = membership().await?;
    let admin = app::models::User::query()
        .filter(app::models::User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    user_lifecycle::suspend_member(member.firm_id, admin.id, member.id, member.revision, "Afastamento").await?;

    assert_eq!(stored_sessions(member.user_id).await?, 0);
    assert_signed_out(&app, &login).await;
    only_remember_cookie(&app, &login, "/erp")
        .await
        .assert_redirect_to("/login");
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn a_removal_erases_the_account_and_ends_the_session(app: Application) -> laravel::Result<()> {
    let login = sign_in(&app, true).await;
    let member = membership().await?;
    Box::pin(member_removal::remove(&member)).await?;

    assert_eq!(stored_sessions(member.user_id).await?, 0);
    assert_signed_out(&app, &login).await;
    only_remember_cookie(&app, &login, "/erp")
        .await
        .assert_redirect_to("/login");
    Ok(())
}

/// A member of two firms who loses the firm they are working in: the session ends, the other firm stays open to them.
#[laravel::test(app = default_sessions)]
async fn losing_the_current_firm_ends_the_session_of_a_member_of_two_firms(app: Application) -> laravel::Result<()> {
    let login = sign_in(&app, false).await;
    let member = membership().await?;
    let other_firm = create!(Firm::factory() {}).await?;
    let profile = Profile::find_or_fail(member.profile_id).await?;
    create!(FirmUser {
        firm_id: other_firm.id,
        user_id: member.user_id,
        profile_id: profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;
    Box::pin(member_removal::remove(&member)).await?;

    app.get("/erp").with_cookies_from(&login).await.assert_forbidden();
    assert_signed_out(&app, &login).await;
    assert_eq!(stored_sessions(member.user_id).await?, 0);
    let again = sign_in(&app, false).await;
    assert_signed_in(&app, &again).await;
    Ok(())
}
