//! What stays when a step fails after the ciência: never a term that runs without anybody knowing (#519).

use app::services::domicilio::outcomes::{Applied, apply};
use laravel::testing::TestResponse;

use super::without_person::{lawyer_left_a_closed_case, told_without_person};
use super::*;

/// Every insert into the table fails until the trigger is gone.
async fn refuse_inserts() -> laravel::Result<()> {
    db::query!(
        "CREATE FUNCTION refuse_insert() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            RAISE EXCEPTION 'broken';
         END; $$"
    )
    .statement()
    .await?;
    Ok(())
}

async fn no_deadline_can_be_stored() -> laravel::Result<()> {
    refuse_inserts().await?;
    db::query!("CREATE TRIGGER refuse_insert BEFORE INSERT ON deadlines FOR EACH ROW EXECUTE FUNCTION refuse_insert()")
        .statement()
        .await?;
    Ok(())
}

pub(super) async fn open_communication(app: &Application, w: &World) -> TestResponse {
    let c = communication("C-1").await;
    app.post(format!("/erp/juridico/domicilio/comunicacoes/{}/abertura", c.id))
        .acting_as(&w.autonomous)
        .json(json!({ "confirmed": true }))
        .await
}

#[laravel::test]
async fn a_ciencia_without_a_deadline_is_announced_and_tried_again(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    sync(&w, date(2027, 3, 8)).await;
    no_deadline_can_be_stored().await?;

    open_communication(&app, &w).await.assert_redirect().assert_session_has(
        "status",
        "Ciência registrada, mas o prazo não foi criado: crie-o manualmente agora.",
    );
    let c = communication("C-1").await;
    assert!(c.opened_at.is_some(), "the ciência is on record");
    assert_eq!((c.outcome.as_str(), c.deadline_id), (OUTCOME_PENDING, None));
    assert_eq!(c.alert_kind.as_deref(), Some("deadline_failed"));
    assert!(deadlines(w.case_a.id).await.is_empty());

    db::query!("DROP TRIGGER refuse_insert ON deadlines")
        .statement()
        .await?;
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    assert_eq!((c.outcome.as_str(), c.alert_kind), (OUTCOME_DEADLINE, None));
    assert_eq!(deadlines(w.case_a.id).await.len(), 1);
    Ok(())
}

/// The alert about the missing deadline takes the place of the one about the late ciência, whose fine is still open.
#[laravel::test]
async fn the_alert_about_a_late_ciencia_comes_back(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    app.travel_to(instant("2027-03-12T15:00:00Z"));
    sync(&w, date(2027, 3, 12)).await;
    no_deadline_can_be_stored().await?;
    open_communication(&app, &w).await.assert_redirect();
    assert_eq!(
        communication("C-1").await.alert_kind.as_deref(),
        Some("deadline_failed")
    );

    db::query!("DROP TRIGGER refuse_insert ON deadlines")
        .statement()
        .await?;
    sync(&w, date(2027, 3, 12)).await;
    let c = communication("C-1").await;
    assert_eq!(c.outcome, OUTCOME_DEADLINE);
    assert_eq!(c.alert_kind.as_deref(), Some("citation_not_confirmed"));
    Ok(())
}

/// A link without its deadline would look finished, so neither stays.
#[laravel::test]
async fn a_link_whose_deadline_fails_is_undone(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut unknown = item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5);
    unknown["numeroProcesso"] = json!("00056780420268260100");
    w.fake.set_items(vec![unknown]);
    app.travel_to(instant("2027-03-19T15:00:00Z"));
    sync(&w, date(2027, 3, 19)).await;
    let c = communication("C-1").await;
    assert_eq!(c.alert_kind.as_deref(), Some("needs_case"));
    let path = format!("/erp/juridico/domicilio/comunicacoes/{}", c.id);
    let link = json!({ "legal_case_id": w.case_a.id });

    no_deadline_can_be_stored().await?;
    app.put(&path)
        .acting_as(&w.autonomous)
        .json(link.clone())
        .await
        .assert_status(500);
    let c = communication("C-1").await;
    assert_eq!((c.legal_case_id, c.alert_kind.as_deref()), (None, Some("needs_case")));

    db::query!("DROP TRIGGER refuse_insert ON deadlines")
        .statement()
        .await?;
    app.put(&path)
        .acting_as(&w.autonomous)
        .json(link)
        .await
        .assert_session_has("status", "Comunicação vinculada; o prazo foi criado.");
    assert_eq!(deadlines(w.case_a.id).await.len(), 1);
    Ok(())
}

#[laravel::test]
async fn a_failing_notice_does_not_undo_the_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    lawyer_left_a_closed_case(&w).await?;
    refuse_inserts().await?;
    db::query!(
        "CREATE TRIGGER refuse_insert BEFORE INSERT ON in_app_notifications
            FOR EACH ROW EXECUTE FUNCTION refuse_insert()"
    )
    .statement()
    .await?;
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    app.travel_to(instant("2027-03-19T15:00:00Z"));
    sync(&w, date(2027, 3, 19)).await;

    assert_eq!(told_without_person(&w.admin).await?, Some(0), "the notice did fail");
    assert_eq!(communication("C-1").await.outcome, OUTCOME_DEADLINE);
    assert_eq!(deadlines(w.case_a.id).await.len(), 1);
    let client = DomicilioClient::find_or_fail(w.client.id).await?;
    assert_eq!(client.last_list_error, None);
    Ok(())
}

/// The listing job read the communication, and then somebody else settled it.
#[laravel::test]
async fn what_was_settled_meanwhile_is_read_again(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    sync(&w, date(2027, 3, 8)).await;
    let seen = communication("C-1").await;
    db::query!("UPDATE domicilio_communications SET outcome = 'cancelled' WHERE id = {seen.id}")
        .update()
        .await?;
    app.travel_to(instant("2027-03-12T15:00:00Z"));
    assert_eq!(apply(&w.client, &seen, None).await?, Applied::Unchanged);
    assert_eq!(communication("C-1").await.alert_kind, None);
    Ok(())
}
