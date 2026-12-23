//! The portal keeps its own sessions on the server, in `portal_sessions` (#472).

use app::models::PortalSession;
use app::services::portal::{self, PORTAL_SESSION_COOKIE};
use laravel::mail;
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::{invite_contact, login_portal, setup_fixture};

#[laravel::test]
async fn a_logout_ends_the_portal_session_also_for_a_page_that_answers_late(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _, contact, _) = setup_fixture().await?;
    let mail = mail::fake();
    invite_contact(&app, &admin, &contact).await;
    let login = login_portal(&app, &mail, "ana@cliente.com.br").await;
    let page = app.get("/portal").with_cookies_from(&login).await;
    // No page sends the portal cookie again, so a late answer cannot put it back into the browser.
    page.assert_ok().assert_cookie_missing(PORTAL_SESSION_COOKIE);

    // A page has read the session; the logout comes before the page notes the activity.
    let mut read_by_page = PortalSession::query()
        .filter(PortalSession::contact_id.eq(contact.id))
        .first_or_fail()
        .await?;
    app.post("/portal/sair")
        .with_cookies_from(&login)
        .await
        .assert_redirect_to("/portal/entrar");
    update!(read_by_page {
        last_activity_at: laravel::now().timestamp() + 1.second()
    })
    .await?;

    let stored = PortalSession::find_or_fail(read_by_page.id).await?;
    assert!(stored.revoked_at.is_some());
    let token = login.cookie(PORTAL_SESSION_COOKIE).expect("portal cookie");
    assert!(portal::authenticate_session(&firm, &token).await?.is_none());
    app.get("/portal")
        .with_cookies_from(&login)
        .await
        .assert_redirect_to("/portal/entrar");
    Ok(())
}
