//! A communication whose linked case has a text that no key opens (#519): it is opened, shown and announced as before.

use app::models::CaseMember;
use laravel::crypt::{Cipher, Encrypter};

use super::failures::open_communication;
use super::*;

/// The linked case is sealed, and its text is under a key that nobody has.
async fn lose_the_text(w: &World) -> laravel::Result<()> {
    let mut case = w.case_a.clone();
    case.seal(w.admin.id).await?;
    let lost = Encrypter::new("test-only-key-that-nobody-has-!!", Cipher::Aes256Cbc)?.encrypt_string("perdido")?;
    db::query!("UPDATE legal_cases SET sealed_text = {lost}, court = NULL WHERE id = {case.id}")
        .update()
        .await?;
    for user in [&w.autonomous, &w.supervised] {
        CaseMember::add(w.firm_a.id, case.id, user.id, Some(w.admin.id)).await?;
    }
    Ok(())
}

/// The opening needs only a time zone. The deadline needs the court, and somebody is told that it is missing.
#[laravel::test]
async fn the_opening_goes_on_and_the_missing_deadline_is_announced(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    sync(&w, date(2027, 3, 8)).await;
    lose_the_text(&w).await?;
    db::query!("UPDATE domicilio_communications SET court_ref = NULL, court_name = NULL")
        .update()
        .await?;

    open_communication(&app, &w).await.assert_redirect().assert_session_has(
        "status",
        "Ciência registrada, mas o prazo não foi criado: crie-o manualmente agora.",
    );
    let c = communication("C-1").await;
    assert!(c.opened_at.is_some(), "the ciência is on record");
    assert_eq!(c.alert_kind.as_deref(), Some("deadline_failed"));
    assert!(deadlines(w.case_a.id).await.is_empty());
    Ok(())
}

/// The number of the listing stands in for the one of the case, with the mask it has without a case.
#[laravel::test]
async fn the_listed_number_is_shown(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    sync(&w, date(2027, 3, 8)).await;
    lose_the_text(&w).await?;
    let shown = async |user: &User, number: &str| {
        app.get("/erp/juridico/domicilio")
            .acting_as(user)
            .await
            .assert_inertia()
            .equals("communications.0.case_number", number);
    };
    shown(&w.admin, CNJ).await;
    shown(&w.supervised, CNJ).await;
    db::query!("UPDATE domicilio_communications SET sealed_at_source = true")
        .update()
        .await?;
    shown(&w.admin, CNJ).await;
    shown(&w.supervised, "Processo em segredo de justiça").await;
    Ok(())
}
