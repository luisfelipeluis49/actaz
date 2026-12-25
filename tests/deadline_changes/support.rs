use app::models::calendar_entry::{AppliesTo, CalendarScope, EntryFields};
use app::models::filing_proof::NewFilingProof;
use app::models::{
    ActivityLog, CalendarEntry, Deadline, DeadlineChange, DeadlineReview, Firm, LegalCase, Publication,
    PublicationDeadline, PublicationReview, User,
};
use app::services::deadline_workflow;
use app::services::publication_reviews::flag_derived_deadlines;
use app::support::deadlines::CalendarEntryType;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::{Date, date};

use crate::common::members::{ADMIN_EMAIL, member_with_permissions, seeded_firm, seeded_user};

pub(super) const LAWYER: [&str; 2] = ["law.cases.view", "law.cases.manage"];
pub(super) const REASON: &str = "Publicação lida com a data errada, conforme certidão.";

/// 01/09/2026, a Tuesday: before every date of these tests.
const NOW: &str = "2026-09-01T15:00:00Z";

pub(super) struct World {
    pub(super) firm: Firm,
    pub(super) admin: User,
    /// Works on deadlines and sees cases that are not confidential.
    pub(super) lawyer: User,
    pub(super) case: LegalCase,
}

pub(super) async fn world(app: &Application) -> laravel::Result<World> {
    app.travel_to(NOW.parse::<Timestamp>()?);
    let firm = seeded_firm().await?;
    let case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Ação de Cobrança A",
        case_number: Some("0001234-56.2026.8.26.0100".to_string()),
    })
    .await?;
    Ok(World {
        admin: seeded_user(ADMIN_EMAIL).await?,
        lawyer: member_with_permissions(&firm, &LAWYER).await?,
        firm,
        case,
    })
}

/// 15 business days from Fri 04/09/2026: fatal Tue 29/09, internal Fri 25/09 (counted by hand in `tests/deadlines`).
pub(super) fn facts(case_id: i64) -> Vec<(&'static str, String)> {
    [
        ("title", "Contestação"),
        ("kind", "procedural"),
        ("trigger_kind", "availability"),
        ("trigger_date", "2026-09-04"),
        ("length", "15"),
        ("unit", "business_days"),
        ("soft_offset_days", "2"),
    ]
    .into_iter()
    .map(|(name, value)| (name, value.to_string()))
    .chain([("legal_case_id", case_id.to_string())])
    .collect()
}

pub(super) fn with(
    mut form: Vec<(&'static str, String)>,
    name: &'static str,
    value: &str,
) -> Vec<(&'static str, String)> {
    form.retain(|(field, _)| *field != name);
    form.push((name, value.to_string()));
    form
}

/// A deadline made through the form, by the administrator.
pub(super) async fn counted(app: &Application, w: &World, assignee: Option<&User>) -> laravel::Result<Deadline> {
    let mut form = facts(w.case.id);
    if let Some(user) = assignee {
        form = with(form, "assignee_id", &user.id.to_string());
    }
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .form(form)
        .await
        .assert_redirect_to("/erp/juridico/prazos");
    Ok(Deadline::query()
        .filter(Deadline::legal_case_id.eq(w.case.id))
        .order_by(Deadline::id.desc())
        .first()
        .await?
        .expect("stored deadline"))
}

pub(super) fn page(deadline: &Deadline) -> String {
    format!("/erp/juridico/prazos/{}", deadline.id)
}

/// The corrected form: 10 days in place of 15, so fatal Tue 22/09/2026.
pub(super) fn correction(w: &World) -> Vec<(&'static str, String)> {
    let mut form = with(facts(w.case.id), "length", "10");
    form.push(("confirmed_fatal_deadline", "2026-09-22".to_string()));
    form.push(("reason", REASON.to_string()));
    form
}

/// A form opened on the deadline as it is now, unless the test says which revision it was opened on.
async fn opened_now(deadline: &Deadline, form: Vec<(&'static str, String)>) -> Vec<(&'static str, String)> {
    if form.iter().any(|(field, _)| *field == "seen_revision") {
        return form;
    }
    let now = Deadline::find_or_fail(deadline.id).await.expect("the deadline");
    with(form, "seen_revision", &now.revision())
}

pub(super) async fn correct(
    app: &Application,
    user: &User,
    deadline: &Deadline,
    form: Vec<(&'static str, String)>,
) -> TestResponse {
    app.put(format!("{}/correcao", page(deadline)))
        .acting_as(user)
        .from(&format!("{}/correcao", page(deadline)))
        .form(opened_now(deadline, form).await)
        .await
}

/// The date of a decision that gives more time: Fri 09/10/2026.
pub(super) fn new_date() -> Vec<(&'static str, String)> {
    [
        ("fatal_deadline", "2026-10-09"),
        ("basis", "judge_extension"),
        ("soft_offset_days", "2"),
        ("reason", REASON),
    ]
    .into_iter()
    .map(|(name, value)| (name, value.to_string()))
    .collect()
}

pub(super) async fn set_date(
    app: &Application,
    user: &User,
    deadline: &Deadline,
    form: Vec<(&'static str, String)>,
) -> TestResponse {
    app.put(format!("{}/data", page(deadline)))
        .acting_as(user)
        .from(&page(deadline))
        .form(opened_now(deadline, form).await)
        .await
}

pub(super) async fn cancel(app: &Application, user: &User, deadline: &Deadline) -> TestResponse {
    let form = vec![("reason", REASON.to_string())];
    app.post(format!("{}/cancelamento", page(deadline)))
        .acting_as(user)
        .from(&page(deadline))
        .form(opened_now(deadline, form).await)
        .await
}

pub(super) async fn history(deadline: &Deadline) -> laravel::Result<Vec<DeadlineChange>> {
    DeadlineChange::all_for(deadline).await
}

/// The reason is stored encrypted and is nowhere else: not in the log, not in a notice.
pub(super) async fn assert_reason_is_only_in_the_history(deadline: &Deadline) -> laravel::Result<()> {
    let id = deadline.id;
    let stored = query!("SELECT reason_encrypted FROM deadline_changes WHERE deadline_id = {id}")
        .scalar::<String>()
        .await?
        .expect("a stored reason");
    assert!(!stored.contains("certidão"), "the reason is encrypted at rest");
    let logs = ActivityLog::query()
        .filter(ActivityLog::subject_id.eq(id))
        .get()
        .await?;
    assert!(logs.iter().all(|log| !log.metadata.to_string().contains("certidão")));
    let told = query!("SELECT count(*) FROM in_app_notifications WHERE body LIKE '%certidão%'")
        .scalar::<i64>()
        .await?;
    assert_eq!(told, Some(0));
    Ok(())
}

pub(super) async fn notices(user: &User, kind: &str) -> laravel::Result<i64> {
    let id = user.id;
    Ok(
        query!("SELECT count(*) FROM in_app_notifications WHERE user_id = {id} AND kind = {kind}")
            .scalar::<i64>()
            .await?
            .unwrap_or_default(),
    )
}

/// A national closure on one day, entered by the firm.
pub(super) async fn closure(w: &World, day: Date) -> laravel::Result<CalendarEntry> {
    CalendarEntry::create_for_firm(
        w.firm.id,
        &w.admin,
        EntryFields {
            scope: CalendarScope::National,
            segment: None,
            court_id: None,
            court_unit_id: None,
            applies_to: AppliesTo::All,
            entry_type: CalendarEntryType::Holiday,
            starts_on: day,
            ends_on: day,
            starts_at: None,
            ends_at: None,
            title: "Feriado de teste".to_string(),
            legal_basis: "Ato de teste".to_string(),
            source_url: None,
            civil_holiday: false,
        },
    )
    .await
}

/// The proposals of the calendar that wait for a decision.
pub(super) async fn proposals(deadline: &Deadline) -> laravel::Result<Vec<DeadlineReview>> {
    DeadlineReview::query()
        .filter(DeadlineReview::deadline_id.eq(deadline.id) & DeadlineReview::status.eq("pending"))
        .get()
        .await
}

/// The publication behind the deadline changed: its open review.
pub(super) async fn flagged(w: &World, deadline: &Deadline) -> laravel::Result<PublicationReview> {
    let publication = create!(Publication::factory() {
        firm_id: w.firm.id,
        legal_case_id: Some(w.case.id),
        availability_date: date(2026, 9, 4),
        content_sha256: "b".repeat(64),
    })
    .await?;
    create!(PublicationDeadline {
        firm_id: w.firm.id,
        publication_id: publication.id,
        deadline_id: deadline.id,
    })
    .await?;
    assert_eq!(flag_derived_deadlines(&publication, &"a".repeat(64), false).await?, 1);
    PublicationReview::query()
        .filter(PublicationReview::deadline_id.eq(deadline.id))
        .first_or_fail()
        .await
}

const PDF: &[u8] = b"%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n";

pub(super) fn proof(filed_at: &str) -> laravel::Result<NewFilingProof> {
    Ok(NewFilingProof {
        bytes: PDF.to_vec(),
        protocol_number: "PJE-2026-000519".to_string(),
        filed_at: filed_at.parse::<Timestamp>()?,
    })
}

/// The deadline of `user`, started and filed by them. The test fakes the disk of the vault.
pub(super) async fn filed_by(w: &World, deadline: Deadline, user: &User) -> laravel::Result<Deadline> {
    let working = deadline_workflow::start(deadline, user).await?;
    let filing = deadline_workflow::file(working, &w.case, user, proof("2026-09-01T12:00:00Z")?).await?;
    Ok(filing.deadline)
}
