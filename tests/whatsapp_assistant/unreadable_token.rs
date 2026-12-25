//! A token that no key opens means "not connected", with the reason, until somebody types another (#519).

use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::testing::TestResponse;

use super::connection::{
    NUMBER, WABA, accepted, answering, check_again, connection_of, firm_and_admin, meta_app, queued_events, replies,
    save, state,
};
use super::registration::{PIN, refused_with, register, waiting, waiting_firm};
use super::*;

/// Puts the column of the firm's connection under a key that nobody has.
async fn lose(firm_id: i64, access: bool) -> laravel::Result<String> {
    let lost = Encrypter::new("test-only-key-that-nobody-has-!!", Cipher::Aes256Cbc)?.encrypt_string("perdido")?;
    let (token, word) = if access {
        (Some(&lost), None)
    } else {
        (None, Some(&lost))
    };
    db::query!(
        "UPDATE whatsapp_connections SET access_token_encrypted = COALESCE({token}, access_token_encrypted),
             verify_token_encrypted = COALESCE({word}, verify_token_encrypted)
         WHERE firm_id = {firm_id}"
    )
    .update()
    .await?;
    Ok(lost)
}

async fn stored(firm_id: i64) -> laravel::Result<(String, String)> {
    let columns = db::query!(
        "SELECT access_token_encrypted, verify_token_encrypted FROM whatsapp_connections WHERE firm_id = {firm_id}"
    );
    Ok(columns.select_one_as::<(String, String)>().await?.expect("connection"))
}

async fn connect_other(firm_id: i64) -> laravel::Result<()> {
    create!(WhatsappConnection {
        firm_id: firm_id,
        waba_id: "300000000000003".to_string(),
        phone_number_id: "400000000000004".to_string(),
        access_token_encrypted: "tok".to_string(),
        verify_token_encrypted: "word-of-the-other".to_string(),
        status: "connected".to_string(),
    })
    .await?;
    Ok(())
}

async fn save_without_tokens(app: &Application, firm: &Firm, admin: &User) -> TestResponse {
    let revision = connection_of(firm.id).await.unwrap().revision;
    app.post(format!("/adm/whatsapp/{}", firm.id))
        .acting_as(admin)
        .json(json!({"waba_id": WABA, "phone_number_id": NUMBER, "expected_revision": revision}))
        .await
}

#[laravel::test(app = meta_app)]
async fn the_page_says_why_and_a_new_token_repairs_it(app: Application) -> laravel::Result<()> {
    let (firm, admin) = firm_and_admin().await?;
    answering(&app, accepted());
    save(&app, &firm, &admin, "system-user-token").await;
    let lost = lose(firm.id, true).await?;

    // Nothing is asked with it, so Meta's script is empty.
    let meta = answering(&app, []);
    check_again(&app, &firm, &admin).await;
    assert!(meta.calls().is_empty());
    let page = app.get("/adm/whatsapp").acting_as(&admin).await;
    page.assert_ok()
        .assert_nothing_reported()
        .assert_inertia()
        .equals("connection.status", "error")
        .equals("connection.last_error_code", "token_unreadable")
        .equals("connection.has_access_token", false)
        .equals("connection.verify_token_unreadable", false);
    assert_eq!(state(&firm).await, ("connected".to_owned(), None), "nothing is stored");

    // Without a token the form is refused, and the stored bytes stay.
    save_without_tokens(&app, &firm, &admin)
        .await
        .assert_invalid(&["access_token"]);
    assert_eq!(stored(firm.id).await?.0, lost);

    answering(&app, accepted());
    save(&app, &firm, &admin, "another-token").await;
    let repaired = connection_of(firm.id).await.unwrap();
    assert_eq!(repaired.read_access_token(), Ok(Some("another-token")));
    assert_eq!(state(&firm).await, ("connected".to_owned(), None));
    Ok(())
}

/// The connection of one firm takes nothing away from the others, and messages are received while it is down.
#[laravel::test(app = meta_app)]
async fn messages_wait_and_other_firms_go_on(app: Application) -> laravel::Result<()> {
    let sent = replies(&app);
    let (firm, admin) = firm_and_admin().await?;
    answering(&app, accepted());
    save(&app, &firm, &admin, "system-user-token").await;
    lose(firm.id, true).await?;
    let (other, other_admin) = firm_and_admin().await?;

    let now = laravel::now().timestamp().as_second();
    let message = webhook_payload(NUMBER, "wamid.unreadable", "5511988880000", "Olá", now);
    deliver_webhook(&app, message).await;
    assert_eq!(queued_events(&firm).await, 1);
    assert!(sent.sent.lock().unwrap().is_empty(), "no answer without a token");

    app.get("/adm/whatsapp").acting_as(&other_admin).await.assert_ok();
    assert_eq!(queued_events(&other).await, 0);

    answering(&app, accepted());
    save(&app, &firm, &admin, "another-token").await;
    assert_eq!(sent.sent.lock().unwrap().len(), 1, "the waiting message is answered");
    let states = db::query!("SELECT status FROM whatsapp_webhook_events WHERE firm_id = {firm.id}")
        .select_as::<(String,)>()
        .await?;
    assert_eq!(states, [("processed".to_owned(),)]);
    Ok(())
}

/// The word that Meta sends when the webhook is set up. Another firm's lost word does not stop the check.
#[laravel::test(app = meta_app)]
async fn a_lost_verify_word_is_kept_and_stops_no_other_firm(app: Application) -> laravel::Result<()> {
    let (firm, admin) = firm_and_admin().await?;
    answering(&app, accepted());
    save(&app, &firm, &admin, "system-user-token").await;
    let lost = lose(firm.id, false).await?;
    let (other, _) = firm_and_admin().await?;
    connect_other(other.id).await?;

    let ask = |word: &str| {
        app.get(format!(
            "/webhooks/whatsapp?hub.mode=subscribe&hub.verify_token={word}&hub.challenge=123"
        ))
    };
    ask("word-of-the-other").await.assert_ok().assert_see("123");
    ask("verify-secret").await.assert_forbidden();

    let page = app.get("/adm/whatsapp").acting_as(&admin).await;
    page.assert_ok()
        .assert_inertia()
        .equals("connection.status", "connected")
        .equals("connection.has_verify_token", false)
        .equals("connection.verify_token_unreadable", true);

    // Saved without a word, the lost one stays; the rest is saved.
    answering(&app, accepted());
    save_without_tokens(&app, &firm, &admin).await.assert_redirect();
    assert_eq!(stored(firm.id).await?.1, lost);
    Ok(())
}

/// The PIN goes to Meta only with a token that can be read.
#[laravel::test(app = meta_app)]
async fn the_number_is_not_registered_without_the_token(app: Application) -> laravel::Result<()> {
    let (firm, admin) = waiting_firm(&app).await?;
    lose(firm.id, true).await?;
    let meta = answering(&app, accepted());
    let refused = refused_with(&register(&app, &firm, &admin, json!(PIN)).await);
    assert!(refused.contains("O token guardado está ilegível"), "{refused}");
    assert!(meta.calls().is_empty());
    assert_eq!(
        state(&firm).await,
        waiting(),
        "the number still waits for its registration"
    );
    Ok(())
}
