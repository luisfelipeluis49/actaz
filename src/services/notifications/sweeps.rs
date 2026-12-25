use laravel::time::{Timestamp, ToSpan, civil};

use crate::models::hearing::hearing_type_label;
use crate::models::legal_case::SEALED_TITLE;
use crate::models::{Deadline, ExpertExamination, Firm, Hearing, LegalCase};
use crate::services::deadline_assignees::{recipients, stranded, who_hears};
use crate::services::stagnation::{TIMEZONE, days_between, sao_paulo_date};
use crate::support::deadlines::format_date_br;

use super::events::{is_case_sealed, notify_needs_assignee, safe_case_label};
use super::{NotificationCategory, NotifyPayload, notify_users, preferences_for_user};

const MAX_LEAD_DAYS: i64 = 30;
const MAX_HEARING_LEAD_HOURS: i64 = 168;

/// (d) Sweeps open deadlines within the configured soft/fatal lead days of whoever answers for them. Idempotent.
pub async fn sweep_deadline_reminders(now: Timestamp) -> laravel::Result<u64> {
    let today = sao_paulo_date(now)?;
    let horizon = today + MAX_LEAD_DAYS.days();
    let deadlines = Deadline::query()
        .filter(
            Deadline::completed_at.is_null()
                & Deadline::cancelled_at.is_null()
                & Deadline::fatal_deadline.ge(today)
                & (Deadline::soft_deadline.le(horizon) | Deadline::fatal_deadline.le(horizon)),
        )
        .order_by(Deadline::id.asc())
        .get()
        .await?;

    let mut sent = 0_u64;
    for deadline in deadlines {
        sent += check_deadline(&deadline, today).await?;
    }
    Ok(sent)
}

async fn check_deadline(deadline: &Deadline, today: civil::Date) -> laravel::Result<u64> {
    let Some(legal_case) = LegalCase::query()
        .filter(LegalCase::firm_id.eq(deadline.firm_id) & LegalCase::id.eq(deadline.legal_case_id))
        .first()
        .await?
    else {
        return Ok(0);
    };
    let mut sent = 0_u64;
    for user_id in recipients(deadline, &legal_case).await? {
        sent += remind_of_deadline(deadline, &legal_case, user_id, today).await?;
    }
    Ok(sent)
}

async fn remind_of_deadline(
    deadline: &Deadline,
    legal_case: &LegalCase,
    user_id: i64,
    today: civil::Date,
) -> laravel::Result<u64> {
    let prefs = preferences_for_user(deadline.firm_id, user_id).await?;
    let mut sent = 0_u64;

    let soft_days = days_between(today, deadline.soft_deadline);
    if (0..=i64::from(prefs.deadline_soft_lead_days)).contains(&soft_days) {
        sent += send_deadline_reminder(deadline, legal_case, user_id, "soft", deadline.soft_deadline).await?;
    }
    let fatal_days = days_between(today, deadline.fatal_deadline);
    if (0..=i64::from(prefs.deadline_fatal_lead_days)).contains(&fatal_days) {
        sent += send_deadline_reminder(deadline, legal_case, user_id, "fatal", deadline.fatal_deadline).await?;
    }
    Ok(sent)
}

/// (g) Tells who can choose a person about deadlines without a responsible person, or with one who lost access to the
/// case or may no longer work on deadlines (#519). Read from the current rules, so every way of losing access is covered.
pub async fn sweep_stranded_deadlines() -> laravel::Result<u64> {
    let mut sent = 0_u64;
    for firm_id in Firm::query().order_by(Firm::id.asc()).pluck(Firm::id).await? {
        for deadline in stranded(firm_id, Deadline::firm_id.eq(firm_id)).await? {
            let case_id = deadline.legal_case_id;
            let legal_case = LegalCase::query()
                .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
                .first()
                .await?;
            if let Some(legal_case) = legal_case {
                sent += notify_needs_assignee(&deadline, &legal_case).await?;
            }
        }
    }
    Ok(sent)
}

async fn send_deadline_reminder(
    deadline: &Deadline,
    legal_case: &LegalCase,
    user_id: i64,
    kind_tag: &str,
    target_date: civil::Date,
) -> laravel::Result<u64> {
    let (title, body) = deadline_reminder_copy(deadline, legal_case, kind_tag, target_date);
    notify_users(
        &[user_id],
        &NotifyPayload {
            firm_id: deadline.firm_id,
            legal_case_id: Some(legal_case.id),
            category: NotificationCategory::DeadlineReminder,
            kind: format!("deadline_{kind_tag}_reminder"),
            title,
            body,
            link_url: Some(format!("/erp/juridico/prazos/{}", deadline.id)),
            dedupe_key: Some(format!("deadline_{kind_tag}:{}:{target_date}", deadline.id)),
        },
    )
    .await
}

fn deadline_reminder_copy(
    deadline: &Deadline,
    legal_case: &LegalCase,
    kind_tag: &str,
    target_date: civil::Date,
) -> (String, String) {
    let label_pt = if kind_tag == "fatal" {
        "prazo fatal"
    } else {
        "prazo interno"
    };
    let date_br = format_date_br(target_date);
    if is_case_sealed(legal_case) {
        return (
            format!("{SEALED_TITLE} — {label_pt} próximo"),
            format!("Um processo sigiloso possui {label_pt} em {date_br}. Acesse o ActaZ para verificar."),
        );
    }
    let case_label = safe_case_label(legal_case);
    (
        format!("Lembrete de {label_pt} ({date_br})"),
        format!(
            "O prazo \"{}\" ({case_label}) vence em {date_br} ({label_pt}).",
            deadline.title
        ),
    )
}

/// (f) Sweeps upcoming hearings and unconcluded expert examinations within each user's `hearing_lead_hours`.
pub async fn sweep_hearing_reminders(now: Timestamp) -> laravel::Result<u64> {
    let mut sent = sweep_hearings(now).await?;
    sent += sweep_examinations(now).await?;
    Ok(sent)
}

async fn sweep_hearings(now: Timestamp) -> laravel::Result<u64> {
    let max_at = now + MAX_HEARING_LEAD_HOURS.hours();
    let hearings = Hearing::query()
        .filter(
            Hearing::status.is_in(["scheduled", "postponed"])
                & Hearing::starts_at.gt(now)
                & Hearing::starts_at.le(max_at),
        )
        .order_by(Hearing::id.asc())
        .get()
        .await?;

    let mut sent = 0_u64;
    for hearing in hearings {
        sent += check_hearing(&hearing, now).await?;
    }
    Ok(sent)
}

async fn check_hearing(hearing: &Hearing, now: Timestamp) -> laravel::Result<u64> {
    let Some(legal_case) = LegalCase::query()
        .filter(LegalCase::firm_id.eq(hearing.firm_id) & LegalCase::id.eq(hearing.legal_case_id))
        .first()
        .await?
    else {
        return Ok(0);
    };
    let mut sent = 0_u64;
    for user_id in who_hears(hearing.responsible_user_id, &legal_case).await? {
        sent += remind_of_hearing(hearing, &legal_case, user_id, now).await?;
    }
    Ok(sent)
}

async fn remind_of_hearing(
    hearing: &Hearing,
    legal_case: &LegalCase,
    user_id: i64,
    now: Timestamp,
) -> laravel::Result<u64> {
    let prefs = preferences_for_user(hearing.firm_id, user_id).await?;
    if hearing.starts_at > now + i64::from(prefs.hearing_lead_hours).hours() {
        return Ok(0);
    }

    let (title, body) = hearing_copy(hearing, legal_case);
    notify_users(
        &[user_id],
        &NotifyPayload {
            firm_id: hearing.firm_id,
            legal_case_id: Some(legal_case.id),
            category: NotificationCategory::Hearing,
            kind: "hearing_reminder".to_string(),
            title,
            body,
            link_url: Some(format!("/erp/juridico/cases/{}", legal_case.id)),
            dedupe_key: Some(format!("hearing:{}:{}", hearing.id, hearing.starts_at.as_second())),
        },
    )
    .await
}

fn hearing_copy(hearing: &Hearing, legal_case: &LegalCase) -> (String, String) {
    let when_br = format_timestamp_sp(hearing.starts_at);
    if is_case_sealed(legal_case) {
        return (
            format!("{SEALED_TITLE} — audiência próxima"),
            format!(
                "Há uma audiência em processo sigiloso agendada para {when_br}. Acesse o ActaZ para ver os detalhes."
            ),
        );
    }
    let kind_label = hearing_type_label(&hearing.hearing_type);
    let case_label = safe_case_label(legal_case);
    (
        format!("{kind_label} em breve"),
        format!("{kind_label} do processo \"{case_label}\" agendada para {when_br}."),
    )
}

async fn sweep_examinations(now: Timestamp) -> laravel::Result<u64> {
    let today = sao_paulo_date(now)?;
    let max_at = now + MAX_HEARING_LEAD_HOURS.hours();
    let max_date = today + 7.days();
    let exams = ExpertExamination::query()
        .filter(
            ExpertExamination::status.ne("concluded")
                & ((ExpertExamination::examination_at.gt(now) & ExpertExamination::examination_at.le(max_at))
                    | (ExpertExamination::report_due_on.ge(today) & ExpertExamination::report_due_on.le(max_date))),
        )
        .order_by(ExpertExamination::id.asc())
        .get()
        .await?;

    let mut sent = 0_u64;
    for exam in exams {
        sent += check_examination(&exam, now, today).await?;
    }
    Ok(sent)
}

async fn check_examination(exam: &ExpertExamination, now: Timestamp, today: civil::Date) -> laravel::Result<u64> {
    let Some(legal_case) = LegalCase::query()
        .filter(LegalCase::firm_id.eq(exam.firm_id) & LegalCase::id.eq(exam.legal_case_id))
        .first()
        .await?
    else {
        return Ok(0);
    };
    let mut sent = 0_u64;
    for user_id in who_hears(exam.responsible_user_id, &legal_case).await? {
        sent += remind_of_examination(exam, &legal_case, user_id, (now, today)).await?;
    }
    Ok(sent)
}

async fn remind_of_examination(
    exam: &ExpertExamination,
    legal_case: &LegalCase,
    user_id: i64,
    (now, today): (Timestamp, civil::Date),
) -> laravel::Result<u64> {
    let prefs = preferences_for_user(exam.firm_id, user_id).await?;
    let mut sent = 0_u64;

    if let Some(exam_at) = exam.examination_at
        && exam_at > now
        && exam_at <= now + i64::from(prefs.hearing_lead_hours).hours()
    {
        sent += send_exam_date_reminder(exam, legal_case, user_id, exam_at).await?;
    }
    if let Some(due_on) = exam.report_due_on {
        let lead_days = (i64::from(prefs.hearing_lead_hours) + 23) / 24;
        let days = days_between(today, due_on);
        if (0..=lead_days).contains(&days) {
            sent += send_exam_report_reminder(exam, legal_case, user_id, due_on).await?;
        }
    }
    Ok(sent)
}

async fn send_exam_date_reminder(
    exam: &ExpertExamination,
    legal_case: &LegalCase,
    user_id: i64,
    exam_at: Timestamp,
) -> laravel::Result<u64> {
    let when_br = format_timestamp_sp(exam_at);
    let (title, body) = if is_case_sealed(legal_case) {
        (
            format!("{SEALED_TITLE} — perícia próxima"),
            format!(
                "Há uma perícia em processo sigiloso agendada para {when_br}. Acesse o ActaZ para ver os detalhes."
            ),
        )
    } else {
        let case_label = safe_case_label(legal_case);
        (
            "Perícia agendada em breve".to_string(),
            format!("A perícia do processo \"{case_label}\" está agendada para {when_br}."),
        )
    };

    notify_users(
        &[user_id],
        &NotifyPayload {
            firm_id: exam.firm_id,
            legal_case_id: Some(legal_case.id),
            category: NotificationCategory::Hearing,
            kind: "examination_reminder".to_string(),
            title,
            body,
            link_url: Some(format!("/erp/juridico/cases/{}", legal_case.id)),
            dedupe_key: Some(format!("examination_at:{}:{}", exam.id, exam_at.as_second())),
        },
    )
    .await
}

async fn send_exam_report_reminder(
    exam: &ExpertExamination,
    legal_case: &LegalCase,
    user_id: i64,
    due_on: civil::Date,
) -> laravel::Result<u64> {
    let date_br = format_date_br(due_on);
    let (title, body) = if is_case_sealed(legal_case) {
        (
            format!("{SEALED_TITLE} — entrega de laudo pericial próxima"),
            format!("Há prazo de entrega de laudo pericial em processo sigiloso previsto para {date_br}."),
        )
    } else {
        let case_label = safe_case_label(legal_case);
        (
            "Entrega de laudo pericial próxima".to_string(),
            format!("A entrega do laudo pericial do processo \"{case_label}\" está prevista para {date_br}."),
        )
    };

    notify_users(
        &[user_id],
        &NotifyPayload {
            firm_id: exam.firm_id,
            legal_case_id: Some(legal_case.id),
            category: NotificationCategory::Hearing,
            kind: "examination_report_reminder".to_string(),
            title,
            body,
            link_url: Some(format!("/erp/juridico/cases/{}", legal_case.id)),
            dedupe_key: Some(format!("examination_report:{}:{due_on}", exam.id)),
        },
    )
    .await
}

fn format_timestamp_sp(ts: Timestamp) -> String {
    match ts.in_tz(TIMEZONE) {
        Ok(zoned) => format!(
            "{} às {:02}:{:02}",
            format_date_br(zoned.date()),
            zoned.hour(),
            zoned.minute()
        ),
        Err(_) => ts.to_string(),
    }
}
