//! The court's time runs also when the lawyer of the case left the firm, and when another client's data is broken
//! (#519).

use super::*;

/// The lawyer of the closed case is removed, as before the hand-over existed, and nobody took the case.
async fn lawyer_left_a_closed_case(w: &World) -> laravel::Result<()> {
    db::query!("UPDATE legal_cases SET status = 'closed' WHERE id = {w.case_a.id}")
        .update()
        .await?;
    db::query!(
        "UPDATE firm_user SET active = false, status = 'removido', removed_at = now()
         WHERE firm_id = {w.firm_a.id} AND user_id = {w.autonomous.id}"
    )
    .update()
    .await?;
    // The listing needs a representative who is still there.
    db::query!("UPDATE domicilio_representatives SET user_id = {w.admin.id} WHERE firm_id = {w.firm_a.id}")
        .update()
        .await?;
    Ok(())
}

async fn told_without_person(user: &User) -> laravel::Result<Option<i64>> {
    db::query!(
        "SELECT count(*) FROM in_app_notifications WHERE kind = 'deadline_without_person' AND user_id = {user.id}"
    )
    .scalar::<i64>()
    .await
}

#[laravel::test]
async fn a_tacit_deadline_in_a_case_of_a_removed_lawyer_exists_and_is_announced(
    app: Application,
) -> laravel::Result<()> {
    let w = world(&app).await?;
    lawyer_left_a_closed_case(&w).await?;
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    app.travel_to(instant("2027-03-19T15:00:00Z"));
    sync(&w, date(2027, 3, 19)).await;

    let rows = deadlines(w.case_a.id).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].assignee_id, None);
    assert_eq!(communication("C-1").await.outcome, OUTCOME_DEADLINE);
    assert_eq!(told_without_person(&w.admin).await?, Some(1));
    assert_eq!(told_without_person(&w.autonomous).await?, Some(0));
    Ok(())
}

#[laravel::test]
async fn an_opening_in_a_case_of_a_removed_lawyer_creates_the_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    lawyer_left_a_closed_case(&w).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    app.post(format!("/erp/juridico/domicilio/comunicacoes/{}/abertura", c.id))
        .acting_as(&w.admin)
        .json(json!({ "confirmed": true }))
        .await
        .assert_redirect()
        .assert_session_has("status", "Ciência registrada e prazo criado.");
    assert_eq!(deadlines(w.case_a.id).await.len(), 1);
    assert_eq!(told_without_person(&w.admin).await?, Some(1));
    Ok(())
}

/// The first client's credentials cannot be decrypted. The second one is read all the same, in the same run.
#[laravel::test]
async fn one_failing_client_does_not_stop_the_next_one(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let broken = w.client.id;
    let good = second_client(&w).await?;
    db::query!("UPDATE domicilio_credentials SET secret = 'ilegivel' WHERE domicilio_client_id = {broken}")
        .update()
        .await?;
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    let summary = sync_all(w.fake.as_ref(), date(2027, 3, 8)).await?;

    assert_eq!((summary.clients, summary.failed_clients), (2, 1));
    assert_eq!(communication("C-1").await.domicilio_client_id, good.id);
    let broken = DomicilioClient::find_or_fail(broken).await?;
    let error = broken.last_list_error.expect("the page of the client says it");
    assert!(error.starts_with("Erro interno"), "{error}");
    assert!(DomicilioClient::find_or_fail(good.id).await?.last_list_error.is_none());
    Ok(())
}

/// A second ready client of another firm.
async fn second_client(w: &World) -> laravel::Result<DomicilioClient> {
    let firm_b = FirmUser::active_for_user(w.admin_b.id)
        .await?
        .expect("membership")
        .firm_id;
    seed_ready_client(firm_b, w.admin_b.id).await
}
