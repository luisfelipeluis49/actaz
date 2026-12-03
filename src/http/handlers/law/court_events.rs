//! Hearings and expert examinations (#30): the "Audiências & Perícias" page, the case dossier section and the
//! helpers shared by their handlers. Behaviour spec: `docs/domain/hearings.md`.

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::{Timestamp, ToSpan, civil};
use laravel::validation::{Field, InvalidInput, RuleError, ValidationRule};
use serde::Serialize;

use crate::http::handlers::agenda::{TIMEZONE, local_day_start, local_today};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::expert_examination::DerivedDeadlineRule;
use crate::models::hearing::HearingDeadlineRule;
use crate::models::{
    DeadlinePolicy, ExpertExamination, ExpertExaminationPolicy, FirmUser, Hearing, HearingPolicy, LegalCase,
    LegalCasePolicy, User,
};
use crate::support::money::parse_brl_cents;

/// Format sent by `<input type="datetime-local">`: a São Paulo wall-clock time without offset.
pub const LOCAL_DATETIME: &str = "%Y-%m-%dT%H:%M";
/// Default length of the "Audiências & Perícias" period.
const DEFAULT_PERIOD_DAYS: i64 = 90;
const MAX_PERIOD_DAYS: i64 = 366;
const MAX_ROWS: u64 = 500;
/// Case statuses (#23) no longer offered when scheduling a new hearing or examination.
const CLOSED_CASE_STATUSES: [&str; 2] = ["closed", "archived"];

// --- Case visibility -------------------------------------------------------------------------------------------

/// The single case-visibility check for hearings and expert examinations: listing, linking and showing all go
/// through it, via [`visible_cases`] and [`find_visible_case`].
/// `law.cases.view` plus the sealed-case allow-list (#28), both enforced by `LegalCasePolicy::view`.
pub async fn can_see_case(user: &User, legal_case: &LegalCase) -> bool {
    LegalCasePolicy::view(user, legal_case).await
}

/// The firm's cases the user may see, ordered by title.
pub async fn visible_cases(user: &User, firm_id: i64) -> laravel::Result<Vec<LegalCase>> {
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user.id, firm_id))
        .order_by(LegalCase::title.asc())
        .order_by(LegalCase::id.asc())
        .get()
        .await?;

    let mut visible = Vec::with_capacity(cases.len());
    for legal_case in cases {
        if can_see_case(user, &legal_case).await {
            visible.push(legal_case);
        }
    }
    Ok(visible)
}

/// The firm's case, or `404` when it belongs to another firm or the user may not see it.
pub async fn find_visible_case(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<LegalCase> {
    let legal_case = LegalCase::query()
        .filter(LegalCase::id.eq(case_id) & LegalCase::visible_to(user.id, firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    if !can_see_case(user, &legal_case).await {
        return Err(laravel::abort(404));
    }
    Ok(legal_case)
}

/// Like [`find_visible_case`], but reports a form error instead of `404` (the case is a form field).
pub async fn linkable_case(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<LegalCase> {
    find_visible_case(user, firm_id, case_id)
        .await
        .map_err(|_| field_error("legal_case_id", "Selecione um processo do escritório."))
}

// --- Views -----------------------------------------------------------------------------------------------------

#[derive(Serialize)]
pub struct HearingView {
    pub id: i64,
    pub legal_case_id: i64,
    pub case_title: Option<String>,
    pub case_number: Option<String>,
    pub hearing_type: String,
    pub mode: String,
    pub status: String,
    /// Local (São Paulo) day and times.
    pub date: civil::Date,
    pub start_time: String,
    pub end_time: Option<String>,
    /// Local `YYYY-MM-DDTHH:MM`, ready for a `datetime-local` input.
    pub starts_local: String,
    pub ends_local: Option<String>,
    pub location: Option<String>,
    pub link: Option<String>,
    pub outcome_notes: Option<String>,
    pub responsible_user_id: Option<i64>,
    pub responsible_name: Option<String>,
}

#[derive(Serialize)]
pub struct ExaminationView {
    pub id: i64,
    pub legal_case_id: i64,
    pub case_title: Option<String>,
    pub case_number: Option<String>,
    pub expert_name: String,
    pub specialty: Option<String>,
    pub appointment_order_date: Option<civil::Date>,
    pub examination_date: Option<civil::Date>,
    pub examination_time: Option<String>,
    pub examination_local: Option<String>,
    pub examination_place: Option<String>,
    pub report_due_on: Option<civil::Date>,
    pub assistant_expert_name: Option<String>,
    pub fee_cents: Option<i64>,
    pub currency: String,
    pub status: String,
    pub notes: Option<String>,
    pub responsible_user_id: Option<i64>,
    pub responsible_name: Option<String>,
}

#[derive(Serialize)]
pub struct MemberOption {
    pub id: i64,
    pub name: String,
}

#[derive(Serialize)]
pub struct CaseOption {
    pub id: i64,
    pub title: String,
    pub case_number: Option<String>,
}

#[derive(Serialize)]
pub struct DerivedRuleOption {
    pub code: &'static str,
    pub title: &'static str,
    pub legal_basis: &'static str,
    pub trigger_event: &'static str,
    pub length: u32,
}

/// Names used to label rows: case titles and numbers, and member names.
pub struct Labels {
    pub cases: HashMap<i64, (String, Option<String>)>,
    pub members: HashMap<i64, String>,
}

impl Labels {
    fn case(&self, id: i64) -> (Option<String>, Option<String>) {
        self.cases
            .get(&id)
            .map(|(title, number)| (Some(title.clone()), number.clone()))
            .unwrap_or((None, None))
    }

    fn member(&self, id: Option<i64>) -> Option<String> {
        id.and_then(|id| self.members.get(&id).cloned())
    }
}

pub fn hearing_view(hearing: Hearing, labels: &Labels) -> laravel::Result<HearingView> {
    let starts = hearing.starts_at.in_tz(TIMEZONE)?;
    let ends = hearing.ends_at.map(|t| t.in_tz(TIMEZONE)).transpose()?;
    let (case_title, case_number) = labels.case(hearing.legal_case_id);

    Ok(HearingView {
        date: starts.date(),
        start_time: starts.strftime("%H:%M").to_string(),
        end_time: ends.as_ref().map(|e| e.strftime("%H:%M").to_string()),
        starts_local: starts.strftime(LOCAL_DATETIME).to_string(),
        ends_local: ends.as_ref().map(|e| e.strftime(LOCAL_DATETIME).to_string()),
        responsible_name: labels.member(hearing.responsible_user_id),
        case_title,
        case_number,
        id: hearing.id,
        legal_case_id: hearing.legal_case_id,
        hearing_type: hearing.hearing_type,
        mode: hearing.mode,
        status: hearing.status,
        location: hearing.location,
        link: hearing.link,
        outcome_notes: hearing.outcome_notes,
        responsible_user_id: hearing.responsible_user_id,
    })
}

pub fn examination_view(examination: ExpertExamination, labels: &Labels) -> laravel::Result<ExaminationView> {
    let at = examination.examination_at.map(|t| t.in_tz(TIMEZONE)).transpose()?;
    let (case_title, case_number) = labels.case(examination.legal_case_id);

    Ok(ExaminationView {
        examination_date: at.as_ref().map(|z| z.date()),
        examination_time: at.as_ref().map(|z| z.strftime("%H:%M").to_string()),
        examination_local: at.as_ref().map(|z| z.strftime(LOCAL_DATETIME).to_string()),
        responsible_name: labels.member(examination.responsible_user_id),
        case_title,
        case_number,
        id: examination.id,
        legal_case_id: examination.legal_case_id,
        expert_name: examination.expert_name,
        specialty: examination.specialty,
        appointment_order_date: examination.appointment_order_date,
        examination_place: examination.examination_place,
        report_due_on: examination.report_due_on,
        assistant_expert_name: examination.assistant_expert_name,
        fee_cents: examination.fee_cents,
        currency: examination.currency,
        status: examination.status,
        notes: examination.notes,
        responsible_user_id: examination.responsible_user_id,
    })
}

pub fn derived_rule_options() -> Vec<DerivedRuleOption> {
    DerivedDeadlineRule::ALL
        .into_iter()
        .map(|rule| DerivedRuleOption {
            code: rule.code(),
            title: rule.title(),
            legal_basis: rule.legal_basis(),
            trigger_event: rule.trigger_event(),
            length: rule.length(),
        })
        .collect()
}

// --- "Audiências & Perícias" page ------------------------------------------------------------------------------

#[laravel::query]
#[derive(Serialize)]
pub struct CourtEventFilters {
    #[validate(one_of("all", "hearing", "expert_examination"))]
    pub kind: Option<String>,
    #[validate(max_length(20))]
    pub status: Option<String>,
    pub responsible_user_id: Option<i64>,
    pub legal_case_id: Option<i64>,
    pub from: Option<civil::Date>,
    pub to: Option<civil::Date>,
}

#[derive(Serialize)]
struct Period {
    start: civil::Date,
    end: civil::Date,
}

#[derive(Serialize)]
struct Permissions {
    can_manage: bool,
    can_create_deadlines: bool,
}

/// Upcoming hearings and expert examinations across the firm's visible cases.
pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<CourtEventFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(HearingPolicy::view_any, ctx.firm.id).await?;

    let today = local_today()?;
    let start = filters.from.unwrap_or(today);
    let end = filters
        .to
        .unwrap_or_else(|| start.saturating_add(DEFAULT_PERIOD_DAYS.days()))
        .max(start)
        .min(start.saturating_add(MAX_PERIOD_DAYS.days()));

    let cases = visible_cases(&user, ctx.firm.id).await?;
    let labels = labels_for(ctx.firm.id, &cases).await?;
    let case_ids: Vec<i64> = cases.iter().map(|c| c.id).collect();
    let kind = filters.kind.as_deref().unwrap_or("all");

    let mut hearings = Vec::new();
    if kind != "expert_examination" {
        let rows = Hearing::query()
            .filter(Hearing::firm_id.eq(ctx.firm.id) & Hearing::legal_case_id.is_in(&case_ids))
            .filter(
                Hearing::starts_at.ge(local_day_start(start)?)
                    & Hearing::starts_at.lt(local_day_start(end.tomorrow()?)?),
            )
            .filter(filters.status.as_deref().map(|s| Hearing::status.eq(s)))
            .filter(
                filters
                    .responsible_user_id
                    .map(|id| Hearing::responsible_user_id.eq(id)),
            )
            .filter(filters.legal_case_id.map(|id| Hearing::legal_case_id.eq(id)))
            .order_by(Hearing::starts_at.asc())
            .order_by(Hearing::id.asc())
            .limit(MAX_ROWS)
            .get()
            .await?;
        for hearing in rows {
            hearings.push(hearing_view(hearing, &labels)?);
        }
    }

    let mut examinations = Vec::new();
    if kind != "hearing" {
        let range_start = local_day_start(start)?;
        let range_end = local_day_start(end.tomorrow()?)?;
        let dated_in_period = (ExpertExamination::examination_at.ge(range_start)
            & ExpertExamination::examination_at.lt(range_end))
            | (ExpertExamination::report_due_on.ge(start) & ExpertExamination::report_due_on.le(end));
        let undated_and_open = ExpertExamination::examination_at.is_null()
            & ExpertExamination::report_due_on.is_null()
            & ExpertExamination::status.ne("concluded");
        let rows = ExpertExamination::query()
            .filter(ExpertExamination::firm_id.eq(ctx.firm.id) & ExpertExamination::legal_case_id.is_in(&case_ids))
            .filter(dated_in_period | undated_and_open)
            .filter(filters.status.as_deref().map(|s| ExpertExamination::status.eq(s)))
            .filter(
                filters
                    .responsible_user_id
                    .map(|id| ExpertExamination::responsible_user_id.eq(id)),
            )
            .filter(filters.legal_case_id.map(|id| ExpertExamination::legal_case_id.eq(id)))
            .order_by(ExpertExamination::examination_at.asc())
            .order_by(ExpertExamination::report_due_on.asc())
            .order_by(ExpertExamination::id.asc())
            .limit(MAX_ROWS)
            .get()
            .await?;
        for examination in rows {
            examinations.push(examination_view(examination, &labels)?);
        }
    }

    let permissions = Permissions {
        can_manage: HearingPolicy::create(&user, ctx.firm.id).await,
        can_create_deadlines: DeadlinePolicy::create(&user, ctx.firm.id).await,
    };

    Ok(inertia::render(
        "Erp/Law/Hearings/Index",
        props! {
            firm => ctx.firm,
            filters => filters,
            period => Period { start, end },
            today => today,
            hearings => hearings,
            examinations => examinations,
            cases => case_options(&cases),
            members => member_options(&labels),
            derived_rules => derived_rule_options(),
            permissions => permissions,
        },
    )
    .without_ssr())
}

// --- Case dossier section --------------------------------------------------------------------------------------

#[derive(Serialize)]
pub struct DossierSection {
    hearings: Vec<HearingView>,
    examinations: Vec<ExaminationView>,
    members: Vec<MemberOption>,
    derived_rules: Vec<DerivedRuleOption>,
    /// Deadlines counted back from a hearing (#103, F4).
    hearing_rules: Vec<HearingRuleOption>,
    can_manage: bool,
    can_create_deadlines: bool,
}

/// A deadline counted back from a hearing (#103, F4).
#[derive(Serialize)]
pub struct HearingRuleOption {
    pub code: &'static str,
    pub title: &'static str,
    pub legal_basis: &'static str,
    pub actor: &'static str,
    pub hearing_type: &'static str,
    pub length: u32,
}

pub fn hearing_rule_options() -> Vec<HearingRuleOption> {
    HearingDeadlineRule::ALL
        .into_iter()
        .map(|rule| HearingRuleOption {
            code: rule.code(),
            title: rule.title(),
            legal_basis: rule.legal_basis(),
            actor: rule.actor(),
            hearing_type: rule.hearing_type(),
            length: rule.length(),
        })
        .collect()
}

/// The "Audiências" and "Perícias" sections of a case dossier; the caller has already authorised the case view.
pub async fn dossier_section(user: &User, legal_case: &LegalCase) -> laravel::Result<DossierSection> {
    let firm_id = legal_case.firm_id;
    let can_see = can_see_case(user, legal_case).await;
    let labels = labels_for(firm_id, std::slice::from_ref(legal_case)).await?;

    let mut hearings = Vec::new();
    let mut examinations = Vec::new();
    if can_see {
        let rows = Hearing::query()
            .filter(Hearing::firm_id.eq(firm_id) & Hearing::legal_case_id.eq(legal_case.id))
            .order_by(Hearing::starts_at.desc())
            .order_by(Hearing::id.desc())
            .get()
            .await?;
        for hearing in rows {
            hearings.push(hearing_view(hearing, &labels)?);
        }

        let rows = ExpertExamination::query()
            .filter(ExpertExamination::firm_id.eq(firm_id) & ExpertExamination::legal_case_id.eq(legal_case.id))
            .order_by(ExpertExamination::id.desc())
            .get()
            .await?;
        for examination in rows {
            examinations.push(examination_view(examination, &labels)?);
        }
    }

    Ok(DossierSection {
        hearings,
        examinations,
        members: member_options(&labels),
        derived_rules: derived_rule_options(),
        hearing_rules: hearing_rule_options(),
        can_manage: can_see && ExpertExaminationPolicy::create(user, firm_id).await,
        can_create_deadlines: can_see && DeadlinePolicy::create(user, firm_id).await,
    })
}

// --- Shared helpers --------------------------------------------------------------------------------------------

async fn labels_for(firm_id: i64, cases: &[LegalCase]) -> laravel::Result<Labels> {
    let user_ids = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_id) & FirmUser::active.eq(true))
        .select_column(FirmUser::user_id);
    let members = User::query()
        .filter(User::id.is_in(user_ids))
        .order_by(User::name.asc())
        .get()
        .await?
        .into_iter()
        .map(|u| (u.id, u.name))
        .collect();

    Ok(Labels {
        cases: cases
            .iter()
            .map(|c| {
                let text = c.text();
                (c.id, (text.title, text.case_number))
            })
            .collect(),
        members,
    })
}

fn member_options(labels: &Labels) -> Vec<MemberOption> {
    let mut members: Vec<MemberOption> = labels
        .members
        .iter()
        .map(|(id, name)| MemberOption {
            id: *id,
            name: name.clone(),
        })
        .collect();
    members.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    members
}

fn case_options(cases: &[LegalCase]) -> Vec<CaseOption> {
    cases
        .iter()
        .filter(|c| !CLOSED_CASE_STATUSES.contains(&c.status.as_str()))
        .map(|c| {
            let text = c.text();
            CaseOption {
                id: c.id,
                title: text.title,
                case_number: text.case_number,
            }
        })
        .collect()
}

/// A São Paulo wall-clock `datetime-local` value as a UTC instant.
pub fn parse_local_instant(value: &str, field: &str) -> laravel::Result<Timestamp> {
    let local = civil::DateTime::strptime(LOCAL_DATETIME, value)
        .map_err(|_| field_error(field, "Informe data e hora válidas."))?;
    Ok(local.in_tz(TIMEZONE)?.timestamp())
}

/// Rejects a responsible member who is not active in the firm, unless the record already had them.
pub async fn ensure_responsible(firm_id: i64, user_id: Option<i64>, current: Option<i64>) -> laravel::Result<()> {
    let Some(user_id) = user_id else {
        return Ok(());
    };
    if Some(user_id) == current {
        return Ok(());
    }
    if FirmUser::active_in_firm(user_id, firm_id).await?.is_none() {
        return Err(field_error(
            "responsible_user_id",
            "Selecione um membro ativo do escritório.",
        ));
    }
    Ok(())
}

pub fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field.to_string(), message.to_string());
    errors.into()
}

/// A pt-BR amount in reais, such as `1.234,56` (stored as integer cents, ADR 0008).
pub struct BrlAmountRule;

impl ValidationRule for BrlAmountRule {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match field.value.and_then(|v| v.as_str()) {
            Some(amount) if parse_brl_cents(amount).is_none() => {
                Err(field.reject("Informe o valor em reais, por exemplo 1.234,56."))
            }
            _ => Ok(()),
        }
    }
}

/// Only members who may manage cases get validation feedback; the handlers re-check the policies...
pub async fn may_manage(request: &Request) -> laravel::Result<bool> {
    let Some(user) = request.user::<User>().await? else {
        return Ok(false);
    };
    let Some(membership) = FirmUser::active_for_user(user.id).await? else {
        return Ok(false);
    };
    Ok(HearingPolicy::create(&user, membership.firm_id).await)
}
