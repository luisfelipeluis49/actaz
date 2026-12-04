//! Follow-ups (#36, ADR 0024). CRM legal rules, rule 7: at most three operational reminders at D+2, D+7 and D+15, the
//! weekend or national-holiday ones moved to the next business day, none once the lead is lost. Sources: CED arts.
//! 39–40; Provimento 205/2021 arts. 1º and 3º; EOAB art. 34, IV. Rule 6 (EOAB art. 1º, II): only the responsible lawyer
//! or an Administrator completes or cancels one.

use app::events::ContactInteractionLogged;
use app::models::{Contact, Firm, FirmUser, LegalCase, User};
use app::seeders;
use app::services::follow_ups::{self, SweepReport, follow_up_dates, is_business_day};
use app::support::deadlines::{CourtRef, NationalCalendar, NonWorkingDays, NonWorkingKind};
use laravel::testing::prelude::*;
use laravel::time::civil::{Date, Weekday};
use laravel::time::{Timestamp, civil};
use laravel::{db, model::create};

const BOARD: &str = "/erp/crm/funil";
const PAGE: &str = "/erp/crm/follow-ups";

fn d(text: &str) -> Date {
    text.parse().expect("valid date")
}

fn instant(text: &str) -> Timestamp {
    text.parse().expect("valid timestamp")
}

// ---------------------------------------------------------------------------------------------------------------
// The date helper (pure).

/// Rule 7's own example: request 08/03/2027 (Monday) → 10/03 (Wednesday), 15/03 (Monday), 23/03/2027 (Tuesday).
#[test]
fn rule_7_example_without_weekends() {
    assert_eq!(d("2027-03-08").weekday(), Weekday::Monday);
    let dates = follow_up_dates(d("2027-03-08"));
    assert_eq!(dates, [d("2027-03-10"), d("2027-03-15"), d("2027-03-23")]);
    assert_eq!(
        dates.map(|date| date.weekday()),
        [Weekday::Wednesday, Weekday::Monday, Weekday::Tuesday]
    );
}

/// Rule 7: "Sends that fall on a weekend go out the next business day (request 12/03/2027 → 15/03, 19/03)". D+2 is
/// Sunday 14/03 → Monday 15/03; D+7 is Friday 19/03; D+15 is Saturday 27/03 → Monday 29/03/2027. Good Friday
/// (26/03/2027) is not on the way and is not a national holiday anyway.
#[test]
fn rule_7_example_with_weekends() {
    assert_eq!(d("2027-03-12").weekday(), Weekday::Friday);
    assert_eq!(d("2027-03-14").weekday(), Weekday::Sunday);
    assert_eq!(d("2027-03-27").weekday(), Weekday::Saturday);
    assert_eq!(
        follow_up_dates(d("2027-03-12")),
        [d("2027-03-15"), d("2027-03-19"), d("2027-03-29")]
    );
}

/// Owner decision on #36: national holidays move a reminder too. 21/04/2027 is a Wednesday and Tiradentes (Lei
/// 662/1949, art. 1º), so a request on Monday 19/04 gets 22/04 (Thursday), 26/04 (Monday) and 04/05/2027 (Tuesday).
#[test]
fn national_holiday_moves_the_reminder() {
    let tiradentes = d("2027-04-21");
    assert_eq!(tiradentes.weekday(), Weekday::Wednesday);
    let reason = NationalCalendar
        .non_working_reason(&CourtRef::unknown(), tiradentes)
        .expect("Tiradentes is in the calendar data");
    assert_eq!(reason.kind, NonWorkingKind::Holiday);
    assert!(reason.description.contains("Tiradentes"));
    assert!(!is_business_day(tiradentes));

    assert_eq!(
        follow_up_dates(d("2027-04-19")),
        [d("2027-04-22"), d("2027-04-26"), d("2027-05-04")]
    );
    assert_eq!(d("2027-05-04").weekday(), Weekday::Tuesday);
}

/// New Year's Day (Lei 662/1949, art. 1º) is Friday 01/01/2027, so D+2 from 30/12/2026 runs to Monday 04/01. D+7 is
/// 06/01/2027: inside the Lei 5.010/1966 art. 62 days and the CPC art. 220 recess, which bind courts only, so it stays.
#[test]
fn new_year_moves_but_court_recess_does_not() {
    assert_eq!(d("2027-01-01").weekday(), Weekday::Friday);
    assert_eq!(
        follow_up_dates(d("2026-12-30")),
        [d("2027-01-04"), d("2027-01-06"), d("2027-01-14")]
    );
}

/// Court calendars and religious days that are not national holidays don't count: Carnaval Monday (08/02/2027) and
/// Good Friday (26/03/2027) stay. 06/02/2027 is a Saturday: D+7 (13/02) and D+15 (21/02) fall on a weekend.
#[test]
fn court_and_religious_days_are_ignored() {
    assert_eq!(d("2027-02-06").weekday(), Weekday::Saturday);
    assert_eq!(
        follow_up_dates(d("2027-02-06")),
        [d("2027-02-08"), d("2027-02-15"), d("2027-02-22")]
    );
    assert_eq!(d("2027-03-24").weekday(), Weekday::Wednesday);
    assert_eq!(d("2027-03-26").weekday(), Weekday::Friday);
    assert_eq!(
        follow_up_dates(d("2027-03-24")),
        [d("2027-03-26"), d("2027-03-31"), d("2027-04-08")]
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Database and HTTP.

async fn seeded(app: &Application) -> laravel::Result<(Firm, User, User, User)> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let user = |email: &'static str| async move { User::query().filter(User::email.eq(email)).first_or_fail().await };
    Ok((
        firm,
        user("admin@gammarogoncalves.com.br").await?,
        user("autonomo@gammarogoncalves.com.br").await?,
        user("colaborador@gammarogoncalves.com.br").await?,
    ))
}

async fn intake(app: &Application, firm_id: i64, user: &User, name: &str) -> laravel::Result<(i64, i64)> {
    app.post("/erp/crm/contacts")
        .acting_as(user)
        .form([("name", name), ("email", "lead@example.test")])
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.eq(name))
        .first_or_fail()
        .await?;
    let contact_id = contact.id;
    let opportunity =
        db::query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    Ok((contact_id, opportunity))
}

async fn stage(firm_id: i64, name: &str) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT id FROM funnel_stages WHERE firm_id = {firm_id} AND name = {name}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

#[derive(db::FromRow, Debug, PartialEq)]
struct Row {
    id: i64,
    sequence: i16,
    due_on: civil::Date,
    status: String,
    cancel_reason: Option<String>,
    responsible_member_id: Option<i64>,
}

async fn follow_ups_of(firm_id: i64, opportunity_id: i64) -> laravel::Result<Vec<Row>> {
    db::query!(
        "SELECT id, sequence, due_on, status, cancel_reason, responsible_member_id FROM follow_ups
            WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id} ORDER BY sequence"
    )
    .select_as::<Row>()
    .await
}

fn statuses(rows: &[Row]) -> Vec<(&str, Option<&str>)> {
    rows.iter()
        .map(|row| (row.status.as_str(), row.cancel_reason.as_deref()))
        .collect()
}

async fn activity_count(firm_id: i64, action: &str, subject_id: i64) -> laravel::Result<i64> {
    Ok(db::query!(
        "SELECT count(*) FROM activity_log WHERE firm_id = {firm_id} AND action = {action} AND subject_id = {subject_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0))
}

async fn member_id(user: &User, firm_id: i64) -> laravel::Result<i64> {
    Ok(FirmUser::active_in_firm(user.id, firm_id).await?.unwrap().id)
}

async fn assign(app: &Application, admin: &User, opportunity: i64, member: Option<i64>) {
    app.patch(format!("{BOARD}/oportunidades/{opportunity}"))
        .acting_as(admin)
        .json(json!({"title": "Atendimento inicial", "practice_area": "civel", "responsible_member_id": member}))
        .await
        .assert_redirect();
}

/// Rule 7: intake opens exactly three follow-ups, at the helper's dates from the São Paulo request date, on every
/// intake path (staff triage, website form, chatbot). Opportunities added by hand later get none.
#[laravel::test]
async fn intake_creates_exactly_three_follow_ups(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
    let today = follow_ups::sao_paulo_date(laravel::now().timestamp())?;
    let expected = follow_up_dates(today);
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Lead com follow-up").await?;
    let rows = follow_ups_of(firm.id, opportunity).await?;
    assert_eq!(rows.iter().map(|row| row.sequence).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(rows.iter().map(|row| row.due_on).collect::<Vec<_>>(), expected);
    assert!(
        rows.iter()
            .all(|row| row.status == "pending" && row.responsible_member_id.is_none())
    );
    for row in &rows {
        app.assert_database_has(
            "activity_log",
            json!({"firm_id": firm.id, "user_id": admin.id, "action": "follow_up.created", "subject_type": "FollowUp",
            "subject_id": row.id, "metadata": {"opportunity_id": opportunity, "contact_id": contact,
            "sequence": row.sequence}}),
        )
        .await;
    }

    app.post(format!("/erp/crm/contacts/{contact}/opportunities"))
        .acting_as(&admin)
        .form([("title", "Outra demanda"), ("practice_area", "civel")])
        .await
        .assert_redirect();
    assert_eq!(
        db::query!("SELECT count(*) FROM follow_ups WHERE firm_id = {firm.id} AND contact_id = {contact}")
            .scalar::<i64>()
            .await?,
        Some(3)
    );

    app.post("/contato")
        .from("/contato")
        .form([
            ("first_name", "Paulo"),
            ("last_name", "Lima"),
            ("email", "paulo@example.com"),
            ("phone", "11999990000"),
            ("message", "Mensagem do formulário."),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();
    app.post("/chatbot/leads")
        .from("/")
        .form([
            ("name", "Marina Alves"),
            ("email", "marina@example.com"),
            ("subject", "Consulta"),
            ("description", "Detalhes."),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();
    for email in ["paulo@example.com", "marina@example.com"] {
        let count = db::query!(
            "SELECT count(*) FROM follow_ups
                JOIN contacts ON contacts.firm_id = follow_ups.firm_id AND contacts.id = follow_ups.contact_id
                WHERE follow_ups.firm_id = {firm.id} AND contacts.email = {email} AND follow_ups.status = 'pending'"
        )
        .scalar::<i64>()
        .await?;
        assert_eq!(count, Some(3), "{email}");
    }
    Ok(())
}

/// Rule 7's cap is in the database: sequence is 1..3 and unique per opportunity.
#[laravel::test]
async fn the_database_allows_at_most_three_per_opportunity(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Limite").await?;
    for sequence in [4_i16, 1, 0] {
        let inserted = db::query!(
            "INSERT INTO follow_ups (firm_id, opportunity_id, contact_id, sequence, due_on)
                VALUES ({firm.id}, {opportunity}, {contact}, {sequence}, DATE '2027-03-10')"
        )
        .statement()
        .await;
        assert!(inserted.is_err(), "sequence {sequence} must be refused");
    }
    assert_eq!(follow_ups_of(firm.id, opportunity).await?.len(), 3);
    Ok(())
}

/// A reply (an inbound entry, not a correction) cancels every open follow-up of the contact in the same transaction.
/// Outbound and internal entries don't.
#[laravel::test]
async fn an_inbound_reply_cancels_the_follow_ups(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Responde").await?;
    let log = |direction: &'static str| {
        app.post(format!("/erp/crm/contacts/{contact}/interactions"))
            .acting_as(&admin)
            .form([
                ("kind", "ligacao"),
                ("direction", direction),
                ("occurred_at", "2026-12-03T09:00"),
                ("summary", "Contato."),
            ])
    };
    log("saida").await.assert_redirect();
    log("interna").await.assert_redirect();
    assert!(
        follow_ups_of(firm.id, opportunity)
            .await?
            .iter()
            .all(|row| row.status == "pending")
    );

    // A correction restates an older entry; it is not a new reply (ADR 0022).
    ContactInteractionLogged {
        firm_id: firm.id,
        actor_user_id: admin.id,
        contact_id: contact,
        interaction_id: 1,
        direction: "entrada".to_owned(),
        corrects_interaction_id: Some(1),
        opportunity_id: None,
    }
    .dispatch()
    .await?;
    assert!(
        follow_ups_of(firm.id, opportunity)
            .await?
            .iter()
            .all(|row| row.status == "pending")
    );

    log("entrada").await.assert_redirect();
    let rows = follow_ups_of(firm.id, opportunity).await?;
    assert_eq!(statuses(&rows), vec![("cancelled", Some("replied")); 3]);
    for row in &rows {
        app.assert_database_has(
            "activity_log",
            json!({"firm_id": firm.id, "user_id": admin.id, "action": "follow_up.cancelled", "subject_id": row.id,
            "metadata": {"opportunity_id": opportunity, "contact_id": contact, "sequence": row.sequence,
            "reason": "replied"}}),
        )
        .await;
    }
    Ok(())
}

/// Rule 7: a lost lead gets no follow-ups; a won one needs none. Reopening never recreates them.
#[laravel::test]
async fn losing_or_winning_cancels_and_reopening_does_not_recreate(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
    let novo = stage(firm.id, "Novo").await?;
    for (name, target, reason) in [("Perde", "Perdido", "lost"), ("Ganha", "Ganho", "won")] {
        let (_, opportunity) = intake(&app, firm.id, &admin, name).await?;
        let target = stage(firm.id, target).await?;
        let mut data = json!({"stage_id": target});
        if reason == "lost" {
            data["loss_reason"] = json!("sem_retorno");
        }
        app.patch(format!("{BOARD}/oportunidades/{opportunity}/etapa"))
            .acting_as(&admin)
            .json(data)
            .await
            .assert_redirect_to(BOARD);
        assert_eq!(
            statuses(&follow_ups_of(firm.id, opportunity).await?),
            vec![("cancelled", Some(reason)); 3]
        );

        app.patch(format!("{BOARD}/oportunidades/{opportunity}/etapa"))
            .acting_as(&admin)
            .json(json!({"stage_id": novo}))
            .await
            .assert_redirect_to(BOARD);
        let rows = follow_ups_of(firm.id, opportunity).await?;
        assert_eq!(statuses(&rows), vec![("cancelled", Some(reason)); 3]);
    }
    Ok(())
}

/// A failed move rolls the cancellation back with it: both run in one transaction.
#[laravel::test]
async fn cancellation_rolls_back_with_the_triggering_change(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
    let (_, opportunity) = intake(&app, firm.id, &admin, "Reverte").await?;
    let lost = stage(firm.id, "Perdido").await?;
    let result: laravel::Result<()> = db::transaction(async |_| {
        app::events::OpportunityLost {
            firm_id: firm.id,
            opportunity_id: opportunity,
        }
        .dispatch()
        .await?;
        let cancelled = db::query!(
            "SELECT count(*) FROM follow_ups WHERE firm_id = {firm.id} AND opportunity_id = {opportunity}
                AND status = 'cancelled'"
        )
        .scalar::<i64>()
        .await?;
        assert_eq!(
            cancelled,
            Some(3),
            "the at_dispatch listener runs inside the transaction"
        );
        Err(laravel::abort(500))
    })
    .await;
    assert!(result.is_err());
    assert!(
        follow_ups_of(firm.id, opportunity)
            .await?
            .iter()
            .all(|row| row.status == "pending")
    );
    let _ = lost;
    Ok(())
}

/// The hourly sweep marks follow-ups due from the São Paulo date, reminds the responsible lawyer or, without one, the
/// Administrators, and is idempotent.
#[laravel::test]
async fn the_sweep_marks_due_once_in_sao_paulo_time(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded(&app).await?;
    let (unassigned_contact, unassigned) = intake(&app, firm.id, &admin, "Sem responsável").await?;
    let (assigned_contact, assigned) = intake(&app, firm.id, &admin, "Com responsável").await?;
    let lawyer_member = member_id(&lawyer, firm.id).await?;
    assign(&app, &admin, assigned, Some(lawyer_member)).await;
    db::query!(
        "UPDATE follow_ups SET due_on = CASE sequence WHEN 1 THEN DATE '2027-03-10' WHEN 2 THEN DATE '2027-03-15'
            ELSE DATE '2027-03-23' END WHERE firm_id = {firm.id}"
    )
    .update()
    .await?;

    // 02:30Z on 10/03 is still 09/03 (23:30) in São Paulo.
    assert_eq!(
        follow_ups::sweep(instant("2027-03-10T02:30:00Z")).await?,
        SweepReport::default()
    );
    let report = follow_ups::sweep(instant("2027-03-10T03:30:00Z")).await?;
    assert_eq!(report, SweepReport { due: 2, cancelled: 0 });
    assert_eq!(
        follow_ups::sweep(instant("2027-03-10T04:30:00Z")).await?,
        SweepReport::default()
    );

    let admins = db::query!(
        "SELECT member.id FROM firm_user AS member JOIN profiles ON profiles.id = member.profile_id
            WHERE member.firm_id = {firm.id} AND member.active AND profiles.name = 'Administrator' ORDER BY member.id"
    )
    .select_as::<MemberId>()
    .await?
    .into_iter()
    .map(|member| member.id)
    .collect::<Vec<_>>();
    assert!(!admins.is_empty());
    for (opportunity, contact, recipients) in [
        (unassigned, unassigned_contact, admins),
        (assigned, assigned_contact, vec![lawyer_member]),
    ] {
        let rows = follow_ups_of(firm.id, opportunity).await?;
        assert_eq!(statuses(&rows), [("due", None), ("pending", None), ("pending", None)]);
        assert_eq!(activity_count(firm.id, "follow_up.due", rows[0].id).await?, 1);
        app.assert_database_has(
            "activity_log",
            json!({"firm_id": firm.id, "user_id": null, "action": "follow_up.due", "subject_id": rows[0].id,
            "metadata": {"opportunity_id": opportunity, "contact_id": contact, "sequence": 1,
            "recipient_member_ids": recipients}}),
        )
        .await;
    }

    let report = follow_ups::sweep(instant("2027-03-23T12:00:00Z")).await?;
    assert_eq!(report, SweepReport { due: 4, cancelled: 0 });
    app.job(app::jobs::SweepFollowUps).await.assert_succeeded();
    assert_eq!(
        statuses(&follow_ups_of(firm.id, assigned).await?),
        [("due", None), ("due", None), ("due", None)]
    );
    Ok(())
}

#[derive(db::FromRow)]
struct MemberId {
    id: i64,
}

/// A missed event can't remind anyone about a lost lead or a lead who replied: the sweep checks the opportunity and the
/// replies before marking a follow-up due, and cancels instead.
#[laravel::test]
async fn the_sweep_guards_against_missed_events(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
    let (_, lost_card) = intake(&app, firm.id, &admin, "Perdido sem evento").await?;
    let (replied_contact, replied_card) = intake(&app, firm.id, &admin, "Respondeu sem evento").await?;
    let (_, open_card) = intake(&app, firm.id, &admin, "Aberto").await?;
    let lost = stage(firm.id, "Perdido").await?;
    // Simulate changes whose events never ran.
    db::query!(
        "UPDATE opportunities SET stage_id = {lost}, status = 'lost', lost_at = now(), loss_reason = 'sem_retorno'
            WHERE firm_id = {firm.id} AND id = {lost_card}"
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO contact_interactions (firm_id, contact_id, author_user_id, kind, direction, occurred_at, summary)
            VALUES ({firm.id}, {replied_contact}, {admin.id}, 'whatsapp', 'entrada', now(), 'Resposta.')"
    )
    .statement()
    .await?;
    db::query!("UPDATE follow_ups SET due_on = DATE '2027-01-04' WHERE firm_id = {firm.id}")
        .update()
        .await?;
    // One open follow-up already due when the loss was missed: it is cancelled too.
    db::query!(
        "UPDATE follow_ups SET status = 'due', reminded_at = now()
            WHERE firm_id = {firm.id} AND opportunity_id = {lost_card} AND sequence = 1"
    )
    .update()
    .await?;

    let report = follow_ups::sweep(instant("2027-01-04T12:00:00Z")).await?;
    assert_eq!(report, SweepReport { due: 3, cancelled: 6 });
    assert_eq!(
        statuses(&follow_ups_of(firm.id, lost_card).await?),
        vec![("cancelled", Some("lost")); 3]
    );
    assert_eq!(
        statuses(&follow_ups_of(firm.id, replied_card).await?),
        vec![("cancelled", Some("replied")); 3]
    );
    assert!(
        follow_ups_of(firm.id, open_card)
            .await?
            .iter()
            .all(|row| row.status == "due")
    );
    assert_eq!(
        follow_ups::sweep(instant("2027-01-04T13:00:00Z")).await?,
        SweepReport::default()
    );
    Ok(())
}

/// The reminder follows the opportunity's responsible lawyer while it is open, including when a trigger clears an
/// ineligible member (EOAB art. 1º, II).
#[laravel::test]
async fn the_responsible_lawyer_follows_the_opportunity(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded(&app).await?;
    let (_, opportunity) = intake(&app, firm.id, &admin, "Responsável").await?;
    let lawyer_member = member_id(&lawyer, firm.id).await?;
    db::query!(
        "UPDATE follow_ups SET status = 'done', done_by_id = {admin.id}, done_at = now()
            WHERE firm_id = {firm.id} AND opportunity_id = {opportunity} AND sequence = 1"
    )
    .update()
    .await?;
    assign(&app, &admin, opportunity, Some(lawyer_member)).await;
    let rows = follow_ups_of(firm.id, opportunity).await?;
    assert_eq!(
        rows.iter().map(|row| row.responsible_member_id).collect::<Vec<_>>(),
        [None, Some(lawyer_member), Some(lawyer_member)]
    );
    db::query!("UPDATE firm_user SET active = false WHERE firm_id = {firm.id} AND id = {lawyer_member}")
        .update()
        .await?;
    let rows = follow_ups_of(firm.id, opportunity).await?;
    assert!(rows.iter().all(|row| row.responsible_member_id.is_none()));
    Ok(())
}

/// Rule 6: the responsible lawyer or an Administrator completes or cancels; another lawyer and a Collaborator can't,
/// and without a responsible lawyer only Administrators can.
#[laravel::test]
async fn only_the_responsible_lawyer_or_an_administrator_handles_a_follow_up(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, collaborator) = seeded(&app).await?;
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Regra seis").await?;
    let rows = follow_ups_of(firm.id, opportunity).await?;
    let (first, second, third) = (rows[0].id, rows[1].id, rows[2].id);

    // Unassigned: the lawyer and the Collaborator are refused.
    for user in [&lawyer, &collaborator] {
        app.post(format!("{PAGE}/{first}/completion"))
            .acting_as(user)
            .await
            .assert_forbidden();
        app.post(format!("{PAGE}/{first}/cancellation"))
            .acting_as(user)
            .await
            .assert_forbidden();
    }
    app.post(format!("{PAGE}/{first}/completion"))
        .acting_as(&admin)
        .from(&format!("/erp/crm/contacts/{contact}"))
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{contact}"));
    app.assert_database_has(
        "follow_ups",
        json!({"id": first, "status": "done", "done_by_id": admin.id}),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "user_id": admin.id, "action": "follow_up.done", "subject_id": first,
        "metadata": {"opportunity_id": opportunity, "contact_id": contact, "sequence": 1}}),
    )
    .await;
    // Done once: a second completion is refused.
    app.post(format!("{PAGE}/{first}/completion"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(422);

    // Assigned to the lawyer: the lawyer and Administrators may act; the Collaborator still can't.
    assign(&app, &admin, opportunity, Some(member_id(&lawyer, firm.id).await?)).await;
    app.post(format!("{PAGE}/{second}/completion"))
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    app.post(format!("{PAGE}/{second}/completion"))
        .acting_as(&lawyer)
        .form([("open_interaction", "1")])
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{contact}?registrar=interacao"));
    app.post(format!("{PAGE}/{third}/cancellation"))
        .acting_as(&lawyer)
        .from(PAGE)
        .await
        .assert_redirect_to(PAGE);
    app.assert_database_has(
        "follow_ups",
        json!({"id": third, "status": "cancelled", "cancel_reason": "manual", "cancelled_by_id": lawyer.id}),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "user_id": lawyer.id, "action": "follow_up.cancelled", "subject_id": third,
        "metadata": {"opportunity_id": opportunity, "contact_id": contact, "sequence": 3, "reason": "manual"}}),
    )
    .await;

    // Assigned to someone else: another AutonomousLawyer is refused.
    let (_, other) = intake(&app, firm.id, &admin, "Outro responsável").await?;
    assign(&app, &admin, other, Some(member_id(&admin, firm.id).await?)).await;
    let other_first = follow_ups_of(firm.id, other).await?[0].id;
    app.post(format!("{PAGE}/{other_first}/cancellation"))
        .acting_as(&lawyer)
        .await
        .assert_forbidden();
    Ok(())
}

/// Collaborators see the follow-ups on the contact detail but get no action on them.
#[laravel::test]
async fn pages_list_follow_ups_by_role(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, collaborator) = seeded(&app).await?;
    let (contact, unassigned) = intake(&app, firm.id, &admin, "Listagem").await?;
    let (_, assigned) = intake(&app, firm.id, &admin, "Do advogado").await?;
    assign(&app, &admin, assigned, Some(member_id(&lawyer, firm.id).await?)).await;

    app.get(format!("/erp/crm/contacts/{contact}"))
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("follow_ups", 3)
        .equals("follow_ups.0.opportunity_id", unassigned)
        .equals("follow_ups.0.can_handle", false);
    app.get(format!("/erp/crm/contacts/{contact}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("follow_ups.0.can_handle", true);

    // Administrators see the whole firm by default and can narrow it to their own and the unassigned ones.
    app.get(PAGE)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/FollowUps")
        .equals("auth.can_receive_follow_ups", true)
        .equals("view_all", true)
        .equals("filters.responsible", "all")
        .has_count("follow_ups.data", 6);
    app.get(format!("{PAGE}?responsible=mine_or_unassigned"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("follow_ups.data", 3)
        .equals("follow_ups.data.0.opportunity_id", unassigned);
    // Lawyers get theirs only, whatever the query says.
    app.get(format!("{PAGE}?responsible=all"))
        .acting_as(&lawyer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("auth.can_receive_follow_ups", true)
        .equals("view_all", false)
        .has_count("follow_ups.data", 3)
        .equals("follow_ups.data.0.opportunity_id", assigned)
        .equals("follow_ups.data.0.can_handle", true);
    app.get(PAGE)
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("auth.can_receive_follow_ups", false)
        .has_count("follow_ups.data", 0);

    app.get(BOARD)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has("opportunities.0.next_follow_up_on")
        .equals("opportunities.0.follow_up_due", false);
    Ok(())
}

/// Another firm's follow-ups answer 404 and never show up (AGENTS.md §5.1).
#[laravel::test]
async fn follow_ups_are_isolated_per_firm(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
    let foreign_firm = create!(Firm::factory() {}).await?;
    let foreign_admin = create!(User::factory() {}).await?;
    let profile_id = FirmUser::active_in_firm(admin.id, firm.id).await?.unwrap().profile_id;
    create!(FirmUser {
        firm_id: foreign_firm.id,
        user_id: foreign_admin.id,
        profile_id: profile_id,
        active: true
    })
    .await?;
    let (_, foreign) = intake(&app, foreign_firm.id, &foreign_admin, "Outro escritório").await?;
    let foreign_id = follow_ups_of(foreign_firm.id, foreign).await?[0].id;

    for action in ["completion", "cancellation"] {
        app.post(format!("{PAGE}/{foreign_id}/{action}"))
            .acting_as(&admin)
            .await
            .assert_not_found();
    }
    app.get(format!("{PAGE}?responsible=all"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("follow_ups.data", 0);
    assert!(
        follow_ups_of(foreign_firm.id, foreign)
            .await?
            .iter()
            .all(|row| row.status == "pending")
    );
    Ok(())
}

#[laravel::test]
async fn intake_just_before_midnight_uses_the_sao_paulo_date(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
    app.travel_to(instant("2027-03-09T02:59:59Z"));
    let (_, opportunity) = intake(&app, firm.id, &admin, "Pedido antes da meia-noite").await?;
    let rows = follow_ups_of(firm.id, opportunity).await?;
    assert_eq!(
        rows.iter().map(|row| row.due_on).collect::<Vec<_>>(),
        [d("2027-03-10"), d("2027-03-15"), d("2027-03-23")],
    );
    Ok(())
}

#[laravel::test]
async fn sweep_rolls_back_a_transition_when_its_audit_insert_fails(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Lead para reprocessar").await?;
    let now = instant("2027-03-10T12:00:00Z");
    db::query!(
        "UPDATE follow_ups SET due_on = CASE WHEN sequence = 1 THEN DATE '2027-03-10' ELSE DATE '2027-03-11' END
            WHERE firm_id = {firm.id} AND opportunity_id = {opportunity}"
    )
    .update()
    .await?;
    let first = follow_ups_of(firm.id, opportunity).await?[0].id;

    db::query!(
        "ALTER TABLE activity_log ADD CONSTRAINT test_follow_up_audit CHECK (action <> 'follow_up.due') NOT VALID"
    )
    .statement()
    .await?;
    assert!(follow_ups::sweep(now).await.is_err());
    assert_eq!(follow_ups_of(firm.id, opportunity).await?[0].status, "pending");
    assert_eq!(activity_count(firm.id, "follow_up.due", first).await?, 0);
    db::query!("ALTER TABLE activity_log DROP CONSTRAINT test_follow_up_audit")
        .statement()
        .await?;
    assert_eq!(follow_ups::sweep(now).await?.due, 1);
    assert_eq!(activity_count(firm.id, "follow_up.due", first).await?, 1);

    create!(LegalCase::factory() { firm_id: firm.id, contact_id: contact }).await?;
    db::query!(
        "ALTER TABLE activity_log ADD CONSTRAINT test_follow_up_audit CHECK (action <> 'follow_up.cancelled') NOT VALID"
    )
    .statement()
    .await?;
    assert!(follow_ups::sweep(now).await.is_err());
    assert_eq!(
        statuses(&follow_ups_of(firm.id, opportunity).await?),
        [("due", None), ("pending", None), ("pending", None)],
    );
    assert_eq!(activity_count(firm.id, "follow_up.cancelled", first).await?, 0);
    db::query!("ALTER TABLE activity_log DROP CONSTRAINT test_follow_up_audit")
        .statement()
        .await?;
    assert_eq!(follow_ups::sweep(now).await?.cancelled, 3);
    assert_eq!(
        statuses(&follow_ups_of(firm.id, opportunity).await?),
        [("cancelled", Some("case_opened")); 3],
    );
    assert_eq!(activity_count(firm.id, "follow_up.cancelled", first).await?, 1);
    Ok(())
}

#[laravel::test]
async fn a_sweep_skips_work_when_another_connection_holds_its_lock(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
    let (_, opportunity) = intake(&app, firm.id, &admin, "Lead aguardando o job").await?;
    db::query!("UPDATE follow_ups SET due_on = DATE '2027-03-10' WHERE firm_id = {firm.id}")
        .update()
        .await?;
    let now = instant("2027-03-10T12:00:00Z");
    // The test connection holds the lock in a savepoint. The sweep uses a different connection.
    let mut other = db::begin().await?;
    let key = follow_ups::SWEEP_LOCK_KEY;
    assert_eq!(
        other
            .query("SELECT pg_try_advisory_xact_lock($1)")
            .bind(key)
            .scalar::<bool>()
            .await?,
        Some(true),
    );
    let skipped = other.scope(async |_| follow_ups::sweep(now).await).await;
    other.rollback().await?;
    assert_eq!(skipped?, SweepReport::default());
    let rows = follow_ups_of(firm.id, opportunity).await?;
    assert_eq!(statuses(&rows), [("pending", None); 3]);
    assert_eq!(activity_count(firm.id, "follow_up.due", rows[0].id).await?, 0);

    assert_eq!(follow_ups::sweep(now).await?.due, 3);
    Ok(())
}

#[laravel::test]
async fn creating_or_updating_a_case_cancels_follow_ups_for_the_linked_contact(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
    let (first_contact, first_opportunity) = intake(&app, firm.id, &admin, "Lead do novo caso").await?;
    let (second_contact, second_opportunity) = intake(&app, firm.id, &admin, "Lead do caso atualizado").await?;
    let title = "Acordo extrajudicial";
    let form = |contact_id: String| {
        [
            ("title", title.to_string()),
            ("case_type", "extrajudicial".to_string()),
            ("status", "active".to_string()),
            ("subject", "Acordo".to_string()),
            ("contact_id", contact_id),
        ]
    };
    app.post("/erp/juridico/processos")
        .acting_as(&admin)
        .form(form(first_contact.to_string()))
        .await
        .assert_redirect();
    let case = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm.id) & LegalCase::title.eq(title))
        .first_or_fail()
        .await?;
    assert_eq!(case.contact_id, Some(first_contact));
    assert_eq!(
        statuses(&follow_ups_of(firm.id, first_opportunity).await?),
        [("cancelled", Some("case_opened")); 3],
    );
    assert_eq!(
        statuses(&follow_ups_of(firm.id, second_opportunity).await?),
        [("pending", None); 3]
    );

    app.put(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&admin)
        .form(form(second_contact.to_string()))
        .await
        .assert_redirect();
    let rows = follow_ups_of(firm.id, second_opportunity).await?;
    assert_eq!(statuses(&rows), [("cancelled", Some("case_opened")); 3]);
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "user_id": null, "action": "follow_up.cancelled", "subject_id": rows[0].id,
            "metadata": {"opportunity_id": second_opportunity, "contact_id": second_contact, "sequence": 1}}),
    )
    .await;
    app.get(format!("/erp/crm/contacts/{second_contact}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("follow_ups.0.status", "cancelled")
        .equals("follow_ups.0.cancel_reason", serde_json::Value::Null);
    Ok(())
}
