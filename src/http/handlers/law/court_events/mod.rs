//! Hearings and expert examinations (#30): the "Audiências & Perícias" page, the case dossier section and the
//! helpers shared by their handlers. Behaviour spec: `docs/domain/hearings.md`.

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::{Timestamp, ToSpan, civil};
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::http::handlers::agenda::{TIMEZONE, local_day_start, local_today};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::expert_examination::DerivedDeadlineRule;
use crate::models::hearing::HearingDeadlineRule;
use crate::models::{
    DeadlinePolicy, ExpertExamination, ExpertExaminationPolicy, FirmUser, Hearing, HearingPolicy, LegalCase,
    LegalCasePolicy, User,
};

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

mod views;
pub use views::*;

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
    let Period { start, end } = Period::of(&filters, today);
    let cases = visible_cases(&user, ctx.firm.id).await?;
    let labels = labels_for(ctx.firm.id, &cases).await?;
    let case_ids: Vec<i64> = cases.iter().map(|c| c.id).collect();
    let scope = Scope {
        firm_id: ctx.firm.id,
        case_ids: &case_ids,
        start,
        end,
        filters: &filters,
    };
    let (hearings, examinations) = listings(&scope, &labels).await?;
    let permissions = Permissions::of(&user, ctx.firm.id).await;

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

impl Period {
    /// The requested period, clamped to at most `MAX_PERIOD_DAYS` from its start.
    fn of(filters: &CourtEventFilters, today: civil::Date) -> Self {
        let start = filters.from.unwrap_or(today);
        let end = filters
            .to
            .unwrap_or_else(|| start.saturating_add(DEFAULT_PERIOD_DAYS.days()))
            .max(start)
            .min(start.saturating_add(MAX_PERIOD_DAYS.days()));
        Self { start, end }
    }
}

impl Permissions {
    async fn of(user: &User, firm_id: i64) -> Self {
        Self {
            can_manage: HearingPolicy::create(user, firm_id).await,
            can_create_deadlines: DeadlinePolicy::create(user, firm_id).await,
        }
    }
}

/// The firm, visible cases, period and filters one listing covers.
struct Scope<'a> {
    firm_id: i64,
    case_ids: &'a [i64],
    start: civil::Date,
    end: civil::Date,
    filters: &'a CourtEventFilters,
}

/// Hearings and examinations in scope; the `kind` filter can leave either list empty.
async fn listings(scope: &Scope<'_>, labels: &Labels) -> laravel::Result<(Vec<HearingView>, Vec<ExaminationView>)> {
    let kind = scope.filters.kind.as_deref().unwrap_or("all");
    let hearings = if kind != "expert_examination" {
        hearing_views(scope, labels).await?
    } else {
        Vec::new()
    };
    let examinations = if kind != "hearing" {
        examination_views(scope, labels).await?
    } else {
        Vec::new()
    };
    Ok((hearings, examinations))
}

async fn hearing_views(scope: &Scope<'_>, labels: &Labels) -> laravel::Result<Vec<HearingView>> {
    let filters = scope.filters;
    let rows = Hearing::query()
        .filter(Hearing::firm_id.eq(scope.firm_id) & Hearing::legal_case_id.is_in(scope.case_ids))
        .filter(
            Hearing::starts_at.ge(local_day_start(scope.start)?)
                & Hearing::starts_at.lt(local_day_start(scope.end.tomorrow()?)?),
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
    rows.into_iter().map(|hearing| hearing_view(hearing, labels)).collect()
}

async fn examination_views(scope: &Scope<'_>, labels: &Labels) -> laravel::Result<Vec<ExaminationView>> {
    let (filters, start, end) = (scope.filters, scope.start, scope.end);
    let range_start = local_day_start(start)?;
    let range_end = local_day_start(end.tomorrow()?)?;
    let dated_in_period = (ExpertExamination::examination_at.ge(range_start)
        & ExpertExamination::examination_at.lt(range_end))
        | (ExpertExamination::report_due_on.ge(start) & ExpertExamination::report_due_on.le(end));
    let undated_and_open = ExpertExamination::examination_at.is_null()
        & ExpertExamination::report_due_on.is_null()
        & ExpertExamination::status.ne("concluded");
    let rows = ExpertExamination::query()
        .filter(ExpertExamination::firm_id.eq(scope.firm_id) & ExpertExamination::legal_case_id.is_in(scope.case_ids))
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
    rows.into_iter()
        .map(|examination| examination_view(examination, labels))
        .collect()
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

/// The court the user named explicitly (trimmed, `None` when blank), checked to be a valid J.TR reference.
pub fn explicit_court_ref(raw: Option<&str>) -> laravel::Result<Option<&str>> {
    let explicit_court = raw.map(str::trim).filter(|s| !s.is_empty());
    if explicit_court.is_some_and(|code| crate::support::deadlines::CourtRef::parse(code).is_none()) {
        return Err(field_error(
            "court_ref",
            "Informe o tribunal no formato J.TR do número CNJ (ex.: 8.26 para o TJSP).",
        ));
    }
    Ok(explicit_court)
}

/// The assignee, when given, must be an active member of the firm.
pub async fn ensure_active_assignee(firm_id: i64, assignee_id: Option<i64>) -> laravel::Result<()> {
    if let Some(assignee_id) = assignee_id
        && FirmUser::active_in_firm(assignee_id, firm_id).await?.is_none()
    {
        return Err(field_error(
            "assignee_id",
            "Selecione um responsável ativo do escritório.",
        ));
    }
    Ok(())
}
