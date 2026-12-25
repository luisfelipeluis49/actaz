//! Between the reading of the work and its hand-over a colleague finishes an item, or gives it to somebody else. That
//! stays as they left it, in every table.
//!
//! A trigger plays the colleague: it runs when the visible case changes hands, which comes first.

use std::collections::HashMap;

use app::models::{Appointment, CaseMember, ExpertExamination, Hearing, LegalCase, Task};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::every_kind::{answers, obligation, opportunity_and_message};
use super::{World, case_of, deadline_of, world};
use crate::common::members::member_with_permissions;

/// The tables, in the order of [`three_of_each`].
const TABLES: [&str; 8] = [
    "deadlines",
    "tasks",
    "hearings",
    "expert_examinations",
    "appointments",
    "document_obligations",
    "opportunities",
    "channel_capture_entries",
];

async fn one_of_each(w: &World) -> laravel::Result<[i64; 8]> {
    let (firm_id, case_id, leaver) = (w.firm.id, w.legal_case.id, Some(w.leaver.id));
    let task = create!(Task::factory() { firm_id: firm_id, assignee_id: leaver, status: "todo" }).await?;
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
    let meeting = create!(Appointment::factory() { firm_id: firm_id, responsible_user_id: leaver }).await?;
    let (opportunity, message) = opportunity_and_message(w).await?;
    Ok([
        deadline_of(&w.legal_case, &w.leaver).await?.id,
        task.id,
        hearing.id,
        examination.id,
        meeting.id,
        obligation(w, w.leaver.id, w.leaver.id, "aberta").await?,
        opportunity,
        message.id,
    ])
}

/// Per table: the item that the colleague finishes, one that nobody touches, and one that the administrator gets.
async fn three_of_each(w: &World) -> laravel::Result<[[i64; 8]; 3]> {
    // The work of the world is no part of this.
    db::query!("DELETE FROM deadlines WHERE id = {w.deadline.id}")
        .statement()
        .await?;
    db::query!("DELETE FROM tasks WHERE assignee_id = {w.leaver.id}")
        .statement()
        .await?;
    Ok([one_of_each(w).await?, one_of_each(w).await?, one_of_each(w).await?])
}

/// Finishes the first item of a person in one table, and gives their last one to somebody else.
async fn finish_and_give() -> laravel::Result<()> {
    db::query!(
        "CREATE FUNCTION finish_and_give(name text, person text, finish text, leaver bigint, taker bigint)
         RETURNS void LANGUAGE plpgsql AS $$
         BEGIN
            EXECUTE format('UPDATE %1$I SET %3$s WHERE id = (SELECT min(id) FROM %1$I WHERE %2$I = %4$s)',
                name, person, finish, leaver);
            EXECUTE format('UPDATE %1$I SET %2$I = %3$s WHERE id = (SELECT max(id) FROM %1$I WHERE %2$I = %4$s)',
                name, person, taker, leaver);
         END; $$"
    )
    .statement()
    .await
    .map(|_| ())
}

/// The colleague is at work in every table while the visible case changes hands.
async fn a_colleague_is_faster() -> laravel::Result<()> {
    finish_and_give().await?;
    db::query!(
        "CREATE FUNCTION colleague_is_faster() RETURNS trigger LANGUAGE plpgsql AS $$
         DECLARE
            old_id bigint := OLD.responsible_user_id;
            new_id bigint := (SELECT id FROM users WHERE email = 'admin@gammarogoncalves.com.br');
            old_member bigint := (SELECT id FROM firm_user WHERE firm_id = NEW.firm_id AND user_id = old_id);
            new_member bigint := (SELECT id FROM firm_user WHERE firm_id = NEW.firm_id AND user_id = new_id);
         BEGIN
            PERFORM finish_and_give(t.name, t.person, t.finish, old_id, new_id) FROM (VALUES
                ('deadlines', 'assignee_id', 'completed_at = now()'),
                ('tasks', 'assignee_id', 'status = ''done'''),
                ('hearings', 'responsible_user_id', 'status = ''held'''),
                ('expert_examinations', 'responsible_user_id', 'status = ''concluded'''),
                ('appointments', 'responsible_user_id', 'title = title'),
                ('document_obligations', 'responsible_user_id', 'status = ''cumprida'', closed_at = now()'),
                ('channel_capture_entries', 'assigned_user_id', 'status = ''handled''')
            ) AS t (name, person, finish);
            PERFORM finish_and_give('opportunities', 'responsible_member_id',
                'status = ''lost'', lost_at = now(), loss_reason = ''outro'', stage_id = (SELECT f.id
                    FROM funnel_stages f WHERE f.firm_id = opportunities.firm_id AND f.kind = ''lost'' LIMIT 1)',
                old_member, new_member);
            RETURN NEW;
         END; $$"
    )
    .statement()
    .await?;
    when_the_visible_case_changes_hands().await
}

/// Runs the function `colleague_is_faster` of the test.
async fn when_the_visible_case_changes_hands() -> laravel::Result<()> {
    db::query!(
        "CREATE TRIGGER colleague_is_faster AFTER UPDATE OF responsible_user_id ON legal_cases
            FOR EACH ROW WHEN (NOT NEW.is_sealed) EXECUTE FUNCTION colleague_is_faster()"
    )
    .statement()
    .await
    .map(|_| ())
}

/// Who has each item now.
async fn people() -> laravel::Result<HashMap<(String, i64), Option<i64>>> {
    let rows = db::query!(
        "SELECT 'deadlines', id, assignee_id FROM deadlines
         UNION ALL SELECT 'tasks', id, assignee_id FROM tasks
         UNION ALL SELECT 'hearings', id, responsible_user_id FROM hearings
         UNION ALL SELECT 'expert_examinations', id, responsible_user_id FROM expert_examinations
         UNION ALL SELECT 'appointments', id, responsible_user_id FROM appointments
         UNION ALL SELECT 'document_obligations', id, responsible_user_id FROM document_obligations
         UNION ALL SELECT 'channel_capture_entries', id, assigned_user_id FROM channel_capture_entries
         UNION ALL SELECT 'opportunities', o.id, m.user_id FROM opportunities o
             LEFT JOIN firm_user m ON m.id = o.responsible_member_id"
    )
    .select_as::<(String, i64, Option<i64>)>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|(table, id, person)| ((table, id), person))
        .collect())
}

#[laravel::test]
async fn finished_and_reassigned_work_stays_as_a_colleague_left_it(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let [finished, untouched, given] = three_of_each(&w).await?;
    a_colleague_is_faster().await?;
    w.remove(&app, &w.admin, &answers(&w))
        .await
        .assert_redirect_to("/adm/users");

    let people = people().await?;
    let of = |ids: [i64; 8]| -> [Option<i64>; 8] {
        std::array::from_fn(|table| people[&(TABLES[table].to_owned(), ids[table])])
    };
    let (leaver, lawyer, admin) = (Some(w.leaver.id), Some(w.lawyer.id), Some(w.admin.id));
    assert_eq!(of(untouched), [lawyer; 8], "open work goes over");
    assert_eq!(of(given), [admin; 8], "the colleague gave it to somebody else");
    // An appointment has no end that somebody marks. A trigger of the CRM takes a person who left off every opportunity.
    let stays = [leaver, leaver, leaver, leaver, lawyer, leaver, None, leaver];
    assert_eq!(of(finished), stays, "finished work, in the order of {TABLES:?}");
    Ok(())
}

/// Three cases of the leaver that the manager of the test may not see, and the lawyer may.
async fn three_hidden_cases(w: &World) -> laravel::Result<Vec<i64>> {
    let mut hidden = Vec::new();
    for _ in 0..3 {
        let mut sealed = case_of(&w.firm, &w.leaver).await?;
        sealed.seal(w.leaver.id).await?;
        CaseMember::add(w.firm.id, sealed.id, w.lawyer.id, None).await?;
        hidden.push(sealed.id);
    }
    Ok(hidden)
}

/// The cases that the manager may not see change hands after the visible one.
#[laravel::test]
async fn a_case_closed_or_reassigned_in_between_stays_as_it_is(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let hidden = three_hidden_cases(&w).await?;
    db::query!(
        "CREATE FUNCTION colleague_is_faster() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            UPDATE legal_cases SET status = 'closed' WHERE id = (SELECT min(id) FROM legal_cases
                WHERE is_sealed AND responsible_user_id = OLD.responsible_user_id);
            UPDATE legal_cases SET responsible_user_id =
                (SELECT id FROM users WHERE email = 'admin@gammarogoncalves.com.br')
            WHERE id = (SELECT max(id) FROM legal_cases
                WHERE is_sealed AND responsible_user_id = OLD.responsible_user_id);
            RETURN NEW;
         END; $$"
    )
    .statement()
    .await?;
    when_the_visible_case_changes_hands().await?;
    let manager = member_with_permissions(&w.firm, &["equipe.gerir", "law.cases.view", "law.cases.manage"]).await?;
    w.remove(&app, &manager, &w.all_to(&w.lawyer))
        .await
        .assert_redirect_to("/adm/users");

    let mut people = Vec::new();
    for id in hidden {
        people.push(LegalCase::find_or_fail(id).await?.responsible_user_id);
    }
    assert_eq!(people, [Some(w.leaver.id), Some(w.lawyer.id), Some(w.admin.id)]);
    Ok(())
}
