//! The kinds of work besides cases, deadlines and tasks, and what must stay as it is.

use app::models::{Appointment, ChannelCaptureEntry, Contact, Deadline, ExpertExamination, Hearing, StagnationAlert};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::{World, world};
use crate::common::members::ADMIN_EMAIL;

/// The kinds that [`fill_the_agenda`] and the others add.
const OTHER_KINDS: [&str; 4] = ["agenda", "obligations", "opportunities", "messages"];

pub(super) fn answers(w: &World) -> Vec<(&'static str, String)> {
    let mut answers = w.all_to(&w.lawyer);
    answers.extend(OTHER_KINDS.map(|kind| (kind, w.lawyer.id.to_string())));
    answers
}

/// An obligation without a case: who is responsible, who made it, and whether it is done.
pub(super) async fn obligation(w: &World, responsible: i64, by: i64, status: &str) -> laravel::Result<i64> {
    let title = laravel::crypt::encrypt_string("Renovar a procuração")?;
    let closed_by = (status != "aberta").then_some(by);
    let id = db::query!(
        "INSERT INTO document_obligations (firm_id, kind, title_encrypted, due_on, series_start_on,
             responsible_user_id, created_by_user_id, updated_by_user_id, closed_by_user_id, closed_at, status)
         VALUES ({w.firm.id}, 'validade_procuracao', {title}, '2028-02-10', '2028-02-10',
             {responsible}, {by}, {by}, {closed_by}, CASE WHEN {status} = 'aberta' THEN NULL ELSE now() END, {status})
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    Ok(id.expect("an obligation"))
}

pub(super) async fn opportunity_and_message(w: &World) -> laravel::Result<(i64, ChannelCaptureEntry)> {
    let contact = create!(Contact::factory() { firm_id: w.firm.id }).await?;
    let opportunity = db::query!(
        "INSERT INTO opportunities (firm_id, contact_id, stage_id, title, responsible_member_id)
         SELECT {w.firm.id}, {contact.id}, id, 'Atendimento inicial', {w.membership.id} FROM funnel_stages
         WHERE firm_id = {w.firm.id} AND kind = 'open' ORDER BY position LIMIT 1 RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    let message = create!(ChannelCaptureEntry {
        firm_id: w.firm.id,
        contact_id: contact.id,
        channel: "manual",
        assigned_user_id: Some(w.leaver.id),
        captured_at: laravel::now().timestamp(),
    })
    .await?;
    Ok((opportunity.expect("an open stage"), message))
}

async fn person_of(table: &str, id: i64) -> laravel::Result<Option<i64>> {
    let person = match table {
        "document_obligations" => {
            db::query!("SELECT responsible_user_id FROM document_obligations WHERE id = {id}")
                .scalar::<Option<i64>>()
                .await?
        }
        _ => {
            db::query!(
                "SELECT fu.user_id FROM opportunities o JOIN firm_user fu ON fu.id = o.responsible_member_id
                 WHERE o.id = {id}"
            )
            .scalar::<Option<i64>>()
            .await?
        }
    };
    Ok(person.flatten())
}

#[laravel::test]
async fn appointments_hearings_and_examinations_go_over(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let (firm_id, case_id, leaver) = (w.firm.id, w.legal_case.id, Some(w.leaver.id));
    let meeting = create!(Appointment::factory() { firm_id: firm_id, responsible_user_id: leaver }).await?;
    let hearing = create!(Hearing::factory() {
        firm_id: firm_id,
        legal_case_id: case_id,
        responsible_user_id: leaver
    })
    .await?;
    let examination = create!(ExpertExamination::factory() {
        firm_id: firm_id,
        legal_case_id: case_id,
        responsible_user_id: leaver
    })
    .await?;
    w.open_work(&app, &w.admin).await.assert_json_path("counts.agenda", 3);
    w.remove(&app, &w.admin, &w.all_to(&w.lawyer))
        .await
        .assert_invalid(&["agenda"]);

    w.remove(&app, &w.admin, &answers(&w))
        .await
        .assert_redirect_to("/adm/users");

    let lawyer = Some(w.lawyer.id);
    assert_eq!(Appointment::find_or_fail(meeting.id).await?.responsible_user_id, lawyer);
    assert_eq!(Hearing::find_or_fail(hearing.id).await?.responsible_user_id, lawyer);
    let examination = ExpertExamination::find_or_fail(examination.id).await?;
    assert_eq!(examination.responsible_user_id, lawyer);
    Ok(())
}

#[laravel::test]
async fn opportunities_and_messages_go_over(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let (opportunity, message) = opportunity_and_message(&w).await?;
    w.open_work(&app, &w.admin)
        .await
        .assert_json_path("counts.opportunities", 1)
        .assert_json_path("counts.messages", 1);

    w.remove(&app, &w.admin, &answers(&w))
        .await
        .assert_redirect_to("/adm/users");

    assert_eq!(person_of("opportunities", opportunity).await?, Some(w.lawyer.id));
    let message = ChannelCaptureEntry::find_or_fail(message.id).await?;
    assert_eq!(message.assigned_user_id, Some(w.lawyer.id));
    assert_eq!(message.assigned_by_user_id, Some(w.admin.id));
    Ok(())
}

/// The successor keeps what they were told about, and nobody else loses anything.
#[laravel::test]
async fn an_obligation_goes_over_and_those_of_colleagues_stay(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let own = obligation(&w, w.leaver.id, w.leaver.id, "aberta").await?;
    let of_a_colleague = obligation(&w, w.admin.id, w.leaver.id, "aberta").await?;
    let done = obligation(&w, w.leaver.id, w.leaver.id, "cumprida").await?;
    let done_by_a_colleague = obligation(&w, w.admin.id, w.leaver.id, "cumprida").await?;
    w.open_work(&app, &w.admin)
        .await
        .assert_json_path("counts.obligations", 1);

    w.remove(&app, &w.admin, &answers(&w))
        .await
        .assert_redirect_to("/adm/users");

    let table = "document_obligations";
    assert_eq!(person_of(table, own).await?, Some(w.lawyer.id));
    assert_eq!(person_of(table, of_a_colleague).await?, Some(w.admin.id));
    assert_eq!(
        person_of(table, done).await?,
        Some(w.leaver.id),
        "finished work keeps its person"
    );
    assert_eq!(person_of(table, done_by_a_colleague).await?, Some(w.admin.id));
    let named = db::query!(
        "SELECT count(*) FROM document_obligations WHERE created_by_user_id = {w.leaver.id}
             OR updated_by_user_id = {w.leaver.id} OR closed_by_user_id = {w.leaver.id}"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(named, Some(0), "as an actor the person is only a pseudonym");
    Ok(())
}

#[laravel::test]
async fn an_alert_about_a_case_without_movement_follows_the_case(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let alert = create!(StagnationAlert::factory() {
        firm_id: w.firm.id,
        legal_case_id: w.legal_case.id,
        responsible_user_id: Some(w.leaver.id),
    })
    .await?;
    w.remove(&app, &w.admin, &w.all_to(&w.lawyer))
        .await
        .assert_redirect_to("/adm/users");
    let alert = StagnationAlert::find_or_fail(alert.id).await?;
    assert_eq!(alert.responsible_user_id, Some(w.lawyer.id));
    Ok(())
}

/// A trigger plays the colleague who finishes the deadline after the work was read and before it is handed over.
#[laravel::test]
async fn what_a_colleague_finished_in_between_stays_as_it_is(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    db::query!(
        "CREATE FUNCTION finish_in_between() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            UPDATE deadlines SET completed_at = now() WHERE legal_case_id = NEW.id;
            RETURN NEW;
         END; $$"
    )
    .statement()
    .await?;
    db::query!(
        "CREATE TRIGGER finish_in_between AFTER UPDATE OF responsible_user_id ON legal_cases
            FOR EACH ROW EXECUTE FUNCTION finish_in_between()"
    )
    .statement()
    .await?;
    w.remove(&app, &w.admin, &w.all_to(&w.lawyer))
        .await
        .assert_redirect_to("/adm/users");

    let deadline: Deadline = w.deadline_now().await?;
    assert!(deadline.completed_at.is_some());
    assert_eq!(
        deadline.assignee_id,
        Some(w.leaver.id),
        "whoever finished it stays on it"
    );
    let told = db::query!("SELECT body FROM in_app_notifications WHERE kind = 'work_handed_over'")
        .scalar::<String>()
        .await?
        .expect("a message");
    assert!(told.contains("1 processo") && !told.contains("prazo"), "{told}");
    Ok(())
}

/// The way of a new deadline is closed as well, and a person of another firm has nothing to do with it.
#[laravel::test]
async fn the_database_takes_no_new_deadline_for_a_removed_person(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    w.remove(&app, &w.admin, &w.all_to(&w.lawyer))
        .await
        .assert_redirect_to("/adm/users");
    let admin = crate::common::members::seeded_user(ADMIN_EMAIL).await?;
    super::deadline_of(&w.legal_case, &admin).await?;
    assert!(super::deadline_of(&w.legal_case, &w.leaver).await.is_err());
    Ok(())
}
