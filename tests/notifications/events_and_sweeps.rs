use app::jobs::{SweepDeadlineReminders, SweepHearingReminders};
use app::models::calendar_entry::{AppliesTo, CalendarEntry, CalendarEntryStatus, CalendarScope};
use app::models::deadline_review::recalculate_for_entry_change;
use app::models::deadline_workflow::WorkflowStatus;
use app::models::filing_proof::NewFilingProof;
use app::models::{Deadline, ExpertExamination, Hearing, InAppNotification, Publication, PublicationDeadline};
use app::services::deadline_workflow;
use app::services::publication_reviews::flag_derived_deadlines;
use app::services::stagnation;
use app::support::deadlines::{CalendarEntryType, LengthUnit, TriggerKind};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{ToSpan, civil::date};

use crate::common::members::{ADMIN_EMAIL, LAWYER_EMAIL, seeded_firm, seeded_user};

use super::create_unsealed_case;

async fn count_by_kind(firm_id: i64, user_id: i64, kind: &str) -> laravel::Result<usize> {
    Ok(InAppNotification::query()
        .filter(
            InAppNotification::firm_id.eq(firm_id)
                & InAppNotification::user_id.eq(user_id)
                & InAppNotification::kind.eq(kind),
        )
        .get()
        .await?
        .len())
}

#[laravel::test(app = app::testing::create)]
async fn publication_review_notifies_assignee(_app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    let legal_case = create_unsealed_case(&firm, &lawyer, "Ação de Cobrança 101").await?;
    let publication = create!(Publication::factory() {
        firm_id: firm.id,
        legal_case_id: Some(legal_case.id),
        source_id: "pub-notif-1".to_string(),
        availability_date: date(2026, 12, 10),
        content_sha256: "b".repeat(64),
    })
    .await?;
    let deadline = create!(Deadline {
        firm_id: firm.id,
        legal_case_id: legal_case.id,
        assignee_id: Some(lawyer.id),
        kind: "procedural".to_string(),
        title: "Contestar ação".to_string(),
        soft_deadline: date(2026, 12, 22),
        fatal_deadline: date(2026, 12, 24),
    })
    .await?;
    create!(PublicationDeadline {
        firm_id: firm.id,
        publication_id: publication.id,
        deadline_id: deadline.id,
    })
    .await?;

    flag_derived_deadlines(&publication, &"a".repeat(64), false).await?;
    assert_eq!(count_by_kind(firm.id, lawyer.id, "publication_review").await?, 1);
    Ok(())
}

#[laravel::test(app = app::testing::create)]
async fn stagnation_alert_notifies_responsible_lawyer(_app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    create_unsealed_case(&firm, &lawyer, "Ação Parada 101").await?;
    db::query!("UPDATE stagnation_rules SET days = 1 WHERE firm_id = {firm.id} AND practice_area IS NULL")
        .update()
        .await?;

    stagnation::sweep(laravel::now().timestamp() + (40 * 24).hours()).await?;
    assert_eq!(count_by_kind(firm.id, lawyer.id, "stagnation_alert").await?, 1);
    Ok(())
}

fn sample_filing_proof() -> NewFilingProof {
    NewFilingProof {
        filed_at: laravel::now().timestamp(),
        protocol_number: "PROT-999".to_string(),
        bytes: b"%PDF-1.4\n%test\n".to_vec(),
    }
}

#[laravel::test(app = app::testing::create)]
async fn deadline_workflow_notifies_assign_file_and_return_without_reason(_app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    let legal_case = create_unsealed_case(&firm, &lawyer, "Ação Trabalhista").await?;
    let deadline = create!(Deadline {
        firm_id: firm.id,
        legal_case_id: legal_case.id,
        kind: "procedural".to_string(),
        title: "Recurso ordinário".to_string(),
        soft_deadline: date(2026, 12, 28),
        fatal_deadline: date(2026, 12, 30),
        workflow_status: Some(WorkflowStatus::Triage),
    })
    .await?;

    let deadline = deadline_workflow::assign(deadline, &legal_case, &admin, lawyer.id, false).await?;
    assert_eq!(count_by_kind(firm.id, lawyer.id, "deadline_assigned").await?, 1);
    let deadline = deadline_workflow::start(deadline, &lawyer).await?;
    let filing = deadline_workflow::file(deadline, &legal_case, &lawyer, sample_filing_proof()).await?;
    assert_eq!(count_by_kind(firm.id, admin.id, "deadline_filed").await?, 1);

    let secret_reason = "Motivo interno confidencial do protocolo";
    deadline_workflow::return_to_work(
        filing.deadline,
        &admin,
        Some(filing.proof.id),
        secret_reason.to_string(),
    )
    .await?;
    let returned = InAppNotification::query()
        .filter(InAppNotification::user_id.eq(lawyer.id) & InAppNotification::kind.eq("deadline_returned"))
        .get()
        .await?;
    assert_eq!(returned.len(), 1);
    assert!(!returned[0].body.contains(secret_reason));
    Ok(())
}

async fn seed_sweep_items(firm_id: i64, case_id: i64, lawyer_id: i64) -> laravel::Result<()> {
    let today = stagnation::sao_paulo_date(laravel::now().timestamp())?;
    create!(Deadline {
        firm_id,
        legal_case_id: case_id,
        assignee_id: Some(lawyer_id),
        kind: "procedural".to_string(),
        title: "Manifestação urgente".to_string(),
        soft_deadline: today + 1.days(),
        fatal_deadline: today + 2.days(),
    })
    .await?;
    create!(Hearing {
        firm_id,
        legal_case_id: case_id,
        responsible_user_id: Some(lawyer_id),
        hearing_type: "conciliation".to_string(),
        starts_at: laravel::now().timestamp() + 6.hours(),
        mode: "virtual".to_string(),
        status: "scheduled".to_string(),
    })
    .await?;
    create!(ExpertExamination {
        firm_id,
        legal_case_id: case_id,
        responsible_user_id: Some(lawyer_id),
        expert_name: "Dr. Perito".to_string(),
        examination_at: Some(laravel::now().timestamp() + 12.hours()),
        report_due_on: Some(today + 1.days()),
        status: "scheduled".to_string(),
    })
    .await?;
    Ok(())
}

#[laravel::test(app = app::testing::create)]
async fn deadline_and_hearing_sweeps_are_idempotent(_app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    let legal_case = create_unsealed_case(&firm, &lawyer, "Ação Cível 2026").await?;
    seed_sweep_items(firm.id, legal_case.id, lawyer.id).await?;

    SweepDeadlineReminders.handle().await?;
    SweepDeadlineReminders.handle().await?;
    SweepHearingReminders.handle().await?;
    SweepHearingReminders.handle().await?;

    assert_eq!(count_by_kind(firm.id, lawyer.id, "deadline_soft_reminder").await?, 1);
    assert_eq!(count_by_kind(firm.id, lawyer.id, "deadline_fatal_reminder").await?, 1);
    assert_eq!(count_by_kind(firm.id, lawyer.id, "hearing_reminder").await?, 1);
    assert_eq!(count_by_kind(firm.id, lawyer.id, "examination_reminder").await?, 1);
    assert_eq!(
        count_by_kind(firm.id, lawyer.id, "examination_report_reminder").await?,
        1
    );
    Ok(())
}

#[laravel::test(app = app::testing::create)]
async fn calendar_proposal_notifies_assignee(_app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    let legal_case = create_unsealed_case(&firm, &lawyer, "Ação Calendário").await?;
    create!(Deadline {
        firm_id: firm.id,
        legal_case_id: legal_case.id,
        assignee_id: Some(lawyer.id),
        kind: "procedural".to_string(),
        title: "Contestação calendário".to_string(),
        soft_deadline: date(2026, 6, 4),
        fatal_deadline: date(2026, 6, 8),
        trigger_kind: Some(TriggerKind::Publication),
        trigger_date: Some(date(2026, 6, 1)),
        length: Some(5),
        unit: Some(LengthUnit::BusinessDays),
        soft_offset_days: 1,
    })
    .await?;
    let entry = create!(CalendarEntry {
        firm_id: Some(firm.id),
        entry_key: "test-cal-notif".to_string(),
        scope: CalendarScope::National,
        applies_to: AppliesTo::All,
        entry_type: CalendarEntryType::Holiday,
        status: CalendarEntryStatus::Active,
        starts_on: date(2026, 6, 3),
        ends_on: date(2026, 6, 3),
        title: "Feriado Teste".to_string(),
        legal_basis: "Portaria 1".to_string(),
        revision: 1,
    })
    .await?;

    assert_eq!(recalculate_for_entry_change(None, &entry, None).await?, 1);
    assert_eq!(count_by_kind(firm.id, lawyer.id, "calendar_proposal").await?, 1);
    Ok(())
}

/// Nobody is on the deadline, and the lawyer of the case left. Whoever can give it to somebody hears about it (#519).
#[laravel::test(app = app::testing::create)]
async fn a_deadline_without_a_person_does_not_run_out_in_silence(_app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    let legal_case = create_unsealed_case(&firm, &lawyer, "Ação encerrada").await?;
    create!(Deadline::factory() {
        firm_id: firm.id,
        legal_case_id: legal_case.id,
        fatal_deadline: stagnation::sao_paulo_date(laravel::now().timestamp())? + 1.day(),
    })
    .await?;
    db::query!(
        "UPDATE firm_user SET active = false, status = 'removido', removed_at = now()
         WHERE firm_id = {firm.id} AND user_id = {lawyer.id}"
    )
    .update()
    .await?;
    SweepDeadlineReminders.handle().await?;
    SweepDeadlineReminders.handle().await?;
    let kind = "deadline_fatal_reminder";
    assert_eq!(count_by_kind(firm.id, admin.id, kind).await?, 1);
    assert_eq!(count_by_kind(firm.id, lawyer.id, kind).await?, 0);
    Ok(())
}
