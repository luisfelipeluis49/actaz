//! Who gets a link, at which address, and what the page tells a stranger.

use app::models::{Firm, FirmUser, User};
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::{
    ADDRESS, EMAIL, ask, give_the_firm_an_address, links, membership, recovery_app, set_password, set_status, token,
    user,
};
use crate::common::members::add_member;

/// What a stranger can see of an answer.
fn visible(response: &laravel::testing::TestResponse) -> (Option<String>, Option<String>, serde_json::Value) {
    response.assert_redirect_to("/esqueci-senha");
    let header = |name: &str| response.header(name).map(ToOwned::to_owned);
    let status = response.session("status").cloned().expect("a message");
    (header("content-type"), header("cache-control"), status)
}

async fn member_with_status(email: &str, status: &str) -> laravel::Result<()> {
    let like = membership().await?;
    let user = create!(User::factory() { email: email }).await?;
    create!(FirmUser {
        firm_id: like.firm_id,
        user_id: user.id,
        profile_id: like.profile_id,
        active: false,
        status: status.to_owned(),
    })
    .await?;
    Ok(())
}

#[laravel::test(app = recovery_app)]
async fn the_answer_does_not_tell_who_has_an_account(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    for status in ["suspenso", "convidado", "removido"] {
        member_with_status(&format!("{status}@example.test"), status).await?;
    }
    let known = visible(&ask(&app, EMAIL).await);
    for email in [
        "ninguem@example.test",
        "suspenso@example.test",
        "convidado@example.test",
        "removido@example.test",
        // Over the limit of this address.
        EMAIL,
    ] {
        assert_eq!(visible(&ask(&app, email).await), known, "{email}");
    }
    links(&mail, 1).await;
    Ok(())
}

#[laravel::test(app = recovery_app)]
async fn the_link_uses_the_address_of_the_firm_and_not_the_host_of_the_request(
    app: Application,
) -> laravel::Result<()> {
    give_the_firm_an_address().await?;
    let mail = mail::fake();
    app.post("http://evil.example.test:9999/esqueci-senha")
        .form([("email", EMAIL)])
        .await
        .assert_redirect();
    let link = links(&mail, 1).await.remove(0);
    assert!(link.starts_with(&format!("{ADDRESS}/redefinir-senha#")), "{link}");
    Ok(())
}

/// Somebody types the address of a member of another firm on this firm's page.
#[laravel::test(app = recovery_app)]
async fn a_member_of_another_firm_is_led_to_their_own_firm(app: Application) -> laravel::Result<()> {
    give_the_firm_an_address().await?;
    let other = create!(Firm::factory() {
        domain: Some("outro.example.test".to_owned())
    })
    .await?;
    let member = membership().await?;
    add_member(&other, &user().await?, member.profile_id).await?;
    set_status(&member, "suspenso").await?;
    let mail = mail::fake();
    app.post(format!("{ADDRESS}/esqueci-senha"))
        .form([("email", EMAIL)])
        .await
        .assert_redirect();
    let link = links(&mail, 1).await.remove(0);
    assert!(
        link.starts_with("https://outro.example.test/redefinir-senha#"),
        "{link}"
    );
    Ok(())
}

/// Active in both firms: the open page decides, and without the page of a firm it is the first one.
#[laravel::test(app = recovery_app)]
async fn a_member_of_two_firms_stays_in_the_firm_of_the_page(app: Application) -> laravel::Result<()> {
    give_the_firm_an_address().await?;
    let second = create!(Firm::factory() {
        domain: Some("outro.example.test".to_owned())
    })
    .await?;
    add_member(&second, &user().await?, membership().await?.profile_id).await?;
    let mail = mail::fake();
    let pages = ["https://outro.example.test", ADDRESS, "https://erp.actaz.test"];
    let mut sent = Vec::new();
    for page in pages {
        app.post(format!("{page}/esqueci-senha"))
            .form([("email", EMAIL)])
            .await
            .assert_redirect();
        sent = links(&mail, sent.len() + 1).await;
        app.travel(91.seconds());
    }
    for (link, origin) in sent.iter().zip(["https://outro.example.test", ADDRESS, ADDRESS]) {
        assert!(link.starts_with(&format!("{origin}/redefinir-senha#")), "{link}");
    }
    Ok(())
}

#[laravel::test(app = recovery_app)]
async fn the_address_may_be_typed_in_capitals(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    ask(&app, " Autonomo@GammaroGoncalves.com.br ").await.assert_redirect();
    let link = links(&mail, 1).await.remove(0);
    set_password(&app, EMAIL, token(&link), super::NEW_PASSWORD)
        .await
        .assert_redirect_to("/login");
    Ok(())
}

#[laravel::test(app = recovery_app)]
async fn one_address_gets_few_links_and_one_client_asks_few_times(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    for sent in 1..=5 {
        ask(&app, EMAIL).await.assert_redirect_to("/esqueci-senha");
        ask(&app, EMAIL).await.assert_redirect_to("/esqueci-senha");
        links(&mail, sent).await;
        app.travel(91.seconds());
    }
    ask(&app, EMAIL).await.assert_redirect_to("/esqueci-senha");
    links(&mail, 5).await;

    for number in 0..5 {
        let email = format!("alguem-{number}@example.test");
        app.post("/esqueci-senha")
            .form([("email", email)])
            .await
            .assert_redirect_to("/esqueci-senha");
    }
    app.post("/esqueci-senha")
        .form([("email", "alguem-6@example.test")])
        .await
        .assert_status(429);
    Ok(())
}

/// The secret is only in the mail: encrypted in the outbox, and not in the activity log.
#[laravel::test(app = recovery_app)]
async fn the_token_is_stored_nowhere_in_plain_text(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    ask(&app, EMAIL).await.assert_redirect();
    let link = links(&mail, 1).await.remove(0);
    let user_id = user().await?.id;
    let bodies = db::query!("SELECT body_encrypted FROM mail_outbox WHERE recipient_user_id = {user_id}")
        .select_as::<String>()
        .await?;
    assert_eq!(bodies.len(), 1);
    assert!(!bodies[0].contains(token(&link)) && !bodies[0].contains("redefinir-senha"));
    let logged = db::query!(
        "SELECT metadata::text FROM activity_log WHERE user_id = {user_id} AND action = 'auth.password_reset_requested'"
    )
    .select_as::<String>()
    .await?;
    assert_eq!(logged, ["{}"]);
    Ok(())
}

#[laravel::test(app = recovery_app)]
async fn a_suspension_after_the_request_makes_the_link_worthless(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    ask(&app, EMAIL).await.assert_redirect();
    let link = links(&mail, 1).await.remove(0);
    let before = user().await?.password;
    set_status(&membership().await?, "suspenso").await?;

    set_password(&app, EMAIL, token(&link), super::NEW_PASSWORD)
        .await
        .assert_invalid(&["token"]);
    assert_eq!(user().await?.password.as_str(), before.as_str());
    Ok(())
}
