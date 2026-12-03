//! Case registry and dossier (Jurídico, #23). Behaviour spec: `docs/domain/cases.md`.

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use laravel::validation::{Field, InvalidInput, RuleError, ValidatesRequest, ValidationRule};
use serde::Serialize;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::legal_case::{CASE_TYPE_EXTRAJUDICIAL, CASE_TYPE_JUDICIAL};
use crate::models::{
    ActivityLog, Contact, Deadline, FirmUser, LegalCase, LegalCasePolicy, Task, User, record_activity,
};
use crate::support::cnj::{CnjError, CnjNumber};
use crate::support::money::{Money, parse_brl_cents};
use crate::support::practice_areas::{PRACTICE_AREAS, is_practice_area};

const PER_PAGE: u64 = 20;
const SUBJECT_TYPE: &str = "LegalCase";
const ACTIVITY_LIMIT: u64 = 100;

#[laravel::query]
#[derive(Serialize)]
pub struct CaseFilters {
    #[default]
    #[validate(max_length(100))]
    pub q: String,
    #[validate(one_of("active", "suspended", "closed", "archived"))]
    pub status: Option<String>,
    #[validate(one_of("judicial", "extrajudicial"))]
    pub case_type: Option<String>,
    #[validate(max_length(64))]
    pub practice_area: Option<String>,
    pub responsible_user_id: Option<i64>,
    #[default = 1]
    #[validate(min_value(1))]
    pub page: u32,
}

/// Create/edit form. Judicial-only fields are dropped server-side for extrajudicial matters.
#[laravel::input]
pub struct CaseInput {
    #[validate(
        required.message("Escolha o tipo do caso."),
        one_of("judicial", "extrajudicial").message("Escolha um tipo de caso válido.")
    )]
    pub case_type: String,
    #[validate(
        required.message("Informe o título do caso."),
        max_length(255).message("Use no máximo :max caracteres.")
    )]
    pub title: String,
    #[validate(
        required.message("Escolha a situação do caso."),
        one_of("active", "suspended", "closed", "archived").message("Escolha uma situação válida.")
    )]
    pub status: String,
    #[validate(max_length(30).message("Use no máximo :max caracteres."), CnjNumberRule)]
    pub case_number: Option<String>,
    #[validate(max_length(255).message("Use no máximo :max caracteres."))]
    pub court: Option<String>,
    #[validate(max_length(255).message("Use no máximo :max caracteres."))]
    pub court_unit: Option<String>,
    #[validate(max_length(255).message("Use no máximo :max caracteres."))]
    pub district: Option<String>,
    #[transform(uppercase)]
    #[validate(one_of(
        "AC", "AL", "AP", "AM", "BA", "CE", "DF", "ES", "GO", "MA", "MT", "MS", "MG", "PA", "PB", "PR", "PE", "PI", "RJ",
        "RN", "RS", "RO", "RR", "SC", "SP", "SE", "TO"
    )
    .message("Escolha uma UF válida."))]
    pub state: Option<String>,
    #[validate(one_of("first", "second", "superior").message("Escolha uma instância válida."))]
    pub instance: Option<String>,
    #[validate(one_of("knowledge", "appeal", "enforcement", "closed").message("Escolha uma fase válida."))]
    pub phase: Option<String>,
    #[validate(PracticeAreaRule)]
    pub practice_area: Option<String>,
    #[validate(
        required_if(case_type, "extrajudicial").message("Informe o assunto do caso extrajudicial."),
        max_length(255).message("Use no máximo :max caracteres.")
    )]
    pub subject: Option<String>,
    #[validate(max_length(255).message("Use no máximo :max caracteres."))]
    pub opposing_party: Option<String>,
    #[validate(BrlAmountRule)]
    pub cause_value: Option<String>,
    #[validate(date.message("Informe uma data válida."))]
    pub opened_on: Option<civil::Date>,
    #[validate(date.message("Informe uma data válida."), ClosedOnRule)]
    pub closed_on: Option<civil::Date>,
    #[validate(max_length(10000).message("Use no máximo :max caracteres."))]
    pub description: Option<String>,
    pub contact_id: Option<i64>,
    pub responsible_user_id: Option<i64>,
}

impl ValidatesRequest for CaseInput {
    /// Only members who may manage cases get validation feedback; the handlers re-check the policy...
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        let Some(user) = request.user::<User>().await? else {
            return Ok(false);
        };
        let Some(membership) = FirmUser::active_for_user(user.id).await? else {
            return Ok(false);
        };

        Ok(LegalCasePolicy::create(&user, membership.firm_id).await)
    }
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<CaseFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalCasePolicy::view_any, ctx.firm.id).await?;

    let mut condition = LegalCase::firm_id.eq(ctx.firm.id);
    let term = filters.q.trim();
    if !term.is_empty() {
        condition &= search_condition(ctx.firm.id, term);
    }
    if let Some(status) = &filters.status {
        condition &= LegalCase::status.eq(status.clone());
    }
    if let Some(case_type) = &filters.case_type {
        condition &= LegalCase::case_type.eq(case_type.clone());
    }
    if let Some(area) = &filters.practice_area {
        condition &= LegalCase::practice_area.eq(area.clone());
    }
    if let Some(responsible) = filters.responsible_user_id {
        condition &= LegalCase::responsible_user_id.eq(responsible);
    }

    let page = LegalCase::query()
        .filter(condition)
        .order_by(LegalCase::updated_at.desc())
        .order_by(LegalCase::id.desc())
        .paginate(PER_PAGE)
        .await?
        .with_query_string();

    let client_names = contact_names(ctx.firm.id, page.items().iter().filter_map(|c| c.contact_id)).await?;
    let user_names = user_names(page.items().iter().filter_map(|c| c.responsible_user_id)).await?;
    let cases = page.map(|c| CaseRow {
        client_name: c.contact_id.and_then(|id| client_names.get(&id).cloned()),
        responsible_name: c.responsible_user_id.and_then(|id| user_names.get(&id).cloned()),
        id: c.id,
        title: c.title,
        case_type: c.case_type,
        case_number: c.case_number,
        subject: c.subject,
        status: c.status,
        practice_area: c.practice_area,
        court: c.court,
        updated_at: c.updated_at,
    });

    let members = firm_members(ctx.firm.id).await?;
    let can_manage = LegalCasePolicy::create(&user, ctx.firm.id).await;

    Ok(inertia::render(
        "Erp/Law/Cases/Index",
        props! {
            firm => ctx.firm,
            cases => cases,
            filters => filters,
            members => members,
            practice_areas => practice_area_options(),
            can_manage => can_manage,
        },
    )
    .without_ssr())
}

pub async fn create(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalCasePolicy::create, ctx.firm.id).await?;

    render_form(&ctx, None).await
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CaseInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalCasePolicy::create, ctx.firm.id).await?;

    let attrs = CaseAttributes::resolve(input, ctx.firm.id, None).await?;
    let legal_case = create!(LegalCase {
        firm_id: ctx.firm.id,
        case_type: attrs.case_type,
        title: attrs.title,
        status: attrs.status,
        case_number: attrs.case_number,
        court: attrs.court,
        court_unit: attrs.court_unit,
        district: attrs.district,
        state: attrs.state,
        instance: attrs.instance,
        phase: attrs.phase,
        practice_area: attrs.practice_area,
        subject: attrs.subject,
        opposing_party: attrs.opposing_party,
        cause_value_cents: attrs.cause_value_cents,
        opened_on: attrs.opened_on,
        closed_on: attrs.closed_on,
        description: attrs.description,
        contact_id: attrs.contact_id,
        responsible_user_id: attrs.responsible_user_id,
    })
    .await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "legal_case.created",
        Some(SUBJECT_TYPE),
        Some(legal_case.id),
        json!({ "case_type": legal_case.case_type, "status": legal_case.status }),
    )
    .await?;

    Ok(Redirect::to(show_path(legal_case.id)).with("status", "Caso cadastrado com sucesso."))
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(case_id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = find_in_firm(ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;

    let client = match legal_case.contact_id {
        Some(id) => Contact::query()
            .filter(Contact::id.eq(id) & Contact::firm_id.eq(ctx.firm.id))
            .first()
            .await?
            .map(|c| ClientSummary {
                id: c.id,
                name: c.name,
                email: c.email,
                phone: c.phone,
            }),
        None => None,
    };
    let responsible = match legal_case.responsible_user_id {
        Some(id) => User::find(id).await?.map(|u| PersonSummary { id: u.id, name: u.name }),
        None => None,
    };

    let deadlines: Vec<DeadlineRow> = Deadline::query()
        .filter(Deadline::firm_id.eq(ctx.firm.id) & Deadline::legal_case_id.eq(legal_case.id))
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|d| DeadlineRow {
            id: d.id,
            title: d.title,
            kind: d.kind,
            soft_deadline: d.soft_deadline,
            fatal_deadline: d.fatal_deadline,
            completed_at: d.completed_at,
        })
        .collect();

    let tasks = Task::query()
        .filter(Task::firm_id.eq(ctx.firm.id) & Task::legal_case_id.eq(legal_case.id))
        .order_by(Task::due_on.asc())
        .order_by(Task::id.asc())
        .get()
        .await?;
    let assignee_names = user_names(tasks.iter().filter_map(|t| t.assignee_id)).await?;
    let tasks: Vec<TaskRow> = tasks
        .into_iter()
        .map(|t| TaskRow {
            assignee_name: t.assignee_id.and_then(|id| assignee_names.get(&id).cloned()),
            id: t.id,
            title: t.title,
            status: t.status,
            area: t.area,
            due_on: t.due_on,
        })
        .collect();

    let logs = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(ctx.firm.id)
                & ActivityLog::subject_type.eq(SUBJECT_TYPE)
                & ActivityLog::subject_id.eq(legal_case.id),
        )
        .order_by(ActivityLog::created_at.desc())
        .order_by(ActivityLog::id.desc())
        .limit(ACTIVITY_LIMIT)
        .get()
        .await?;
    let actor_names = user_names(logs.iter().filter_map(|l| l.user_id)).await?;
    let activity: Vec<ActivityRow> = logs
        .into_iter()
        .map(|l| ActivityRow {
            user_name: l.user_id.and_then(|id| actor_names.get(&id).cloned()),
            id: l.id,
            action: l.action,
            metadata: l.metadata,
            created_at: l.created_at,
        })
        .collect();

    Ok(inertia::render(
        "Erp/Law/Cases/Show",
        props! {
            firm => ctx.firm,
            can_manage => LegalCasePolicy::update(&user, &legal_case).await,
            practice_areas => practice_area_options(),
            legal_case => CaseView::from(legal_case),
            client => client,
            responsible => responsible,
            deadlines => deadlines,
            tasks => tasks,
            activity => activity,
        },
    )
    .without_ssr())
}

pub async fn edit(Authenticated(user): Authenticated<User>, Params(case_id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = find_in_firm(ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    render_form(&ctx, Some(legal_case)).await
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<CaseInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut legal_case = find_in_firm(ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    let attrs = CaseAttributes::resolve(input, ctx.firm.id, legal_case.responsible_user_id).await?;
    let before = legal_case.clone();
    update!(legal_case {
        case_type: attrs.case_type,
        title: attrs.title,
        status: attrs.status,
        case_number: attrs.case_number,
        court: attrs.court,
        court_unit: attrs.court_unit,
        district: attrs.district,
        state: attrs.state,
        instance: attrs.instance,
        phase: attrs.phase,
        practice_area: attrs.practice_area,
        subject: attrs.subject,
        opposing_party: attrs.opposing_party,
        cause_value_cents: attrs.cause_value_cents,
        opened_on: attrs.opened_on,
        closed_on: attrs.closed_on,
        description: attrs.description,
        contact_id: attrs.contact_id,
        responsible_user_id: attrs.responsible_user_id,
    })
    .await?;

    let changed = changed_fields(&before, &legal_case);
    if !changed.is_empty() {
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "legal_case.updated",
            Some(SUBJECT_TYPE),
            Some(legal_case.id),
            json!({ "fields": changed }),
        )
        .await?;
    }
    if before.status != legal_case.status {
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "legal_case.status_changed",
            Some(SUBJECT_TYPE),
            Some(legal_case.id),
            json!({ "from": before.status, "to": legal_case.status }),
        )
        .await?;
    }

    Ok(Redirect::to(show_path(legal_case.id)).with("status", "Caso atualizado com sucesso."))
}

/// Validated form values after firm checks and normalization.
struct CaseAttributes {
    case_type: String,
    title: String,
    status: String,
    case_number: Option<String>,
    court: Option<String>,
    court_unit: Option<String>,
    district: Option<String>,
    state: Option<String>,
    instance: Option<String>,
    phase: Option<String>,
    practice_area: Option<String>,
    subject: Option<String>,
    opposing_party: Option<String>,
    cause_value_cents: Option<i64>,
    opened_on: Option<civil::Date>,
    closed_on: Option<civil::Date>,
    description: Option<String>,
    contact_id: Option<i64>,
    responsible_user_id: Option<i64>,
}

impl CaseAttributes {
    /// `current_responsible` is the case's stored responsible member: keeping it is allowed even if
    /// that member was deactivated since, so unrelated edits don't fail or clear it...
    async fn resolve(input: CaseInput, firm_id: i64, current_responsible: Option<i64>) -> laravel::Result<Self> {
        let mut errors = InvalidInput::new();

        if let Some(contact_id) = input.contact_id {
            let in_firm = Contact::query()
                .filter(Contact::id.eq(contact_id) & Contact::firm_id.eq(firm_id))
                .exists()
                .await?;
            if !in_firm {
                errors.add("contact_id", "Escolha um cliente cadastrado neste escritório.");
            }
        }
        if let Some(user_id) = input.responsible_user_id
            && Some(user_id) != current_responsible
            && FirmUser::active_in_firm(user_id, firm_id).await?.is_none()
        {
            errors.add("responsible_user_id", "Escolha um responsável ativo neste escritório.");
        }
        if !errors.is_empty() {
            return Err(errors.into());
        }

        let judicial = input.case_type == CASE_TYPE_JUDICIAL;
        let judicial_only = |value: Option<String>| if judicial { value } else { None };
        let case_number = input
            .case_number
            .as_deref()
            .and_then(|n| CnjNumber::parse(n).ok())
            .map(|n| n.to_string());
        let closed_on = match input.closed_on {
            None if matches!(input.status.as_str(), "closed" | "archived") => Some(today_in_sao_paulo()?),
            other => other,
        };

        Ok(Self {
            case_number: judicial_only(case_number),
            court: judicial_only(input.court),
            court_unit: judicial_only(input.court_unit),
            district: judicial_only(input.district),
            state: judicial_only(input.state),
            instance: judicial_only(input.instance),
            phase: judicial_only(input.phase),
            subject: input.subject,
            case_type: if judicial {
                CASE_TYPE_JUDICIAL.to_string()
            } else {
                CASE_TYPE_EXTRAJUDICIAL.to_string()
            },
            title: input.title,
            status: input.status,
            practice_area: input.practice_area,
            opposing_party: input.opposing_party,
            cause_value_cents: input.cause_value.as_deref().and_then(parse_brl_cents),
            opened_on: input.opened_on,
            closed_on,
            description: input.description,
            contact_id: input.contact_id,
            responsible_user_id: input.responsible_user_id,
        })
    }
}

/// Case fields sent to pages. `is_sealed` and fee columns stay server-side (TODO(#28)).
#[derive(Serialize)]
struct CaseView {
    id: i64,
    case_type: String,
    title: String,
    status: String,
    case_number: Option<String>,
    court: Option<String>,
    court_unit: Option<String>,
    district: Option<String>,
    state: Option<String>,
    instance: Option<String>,
    phase: Option<String>,
    practice_area: Option<String>,
    subject: Option<String>,
    opposing_party: Option<String>,
    cause_value_cents: Option<i64>,
    cause_value: Option<String>,
    opened_on: Option<civil::Date>,
    closed_on: Option<civil::Date>,
    description: Option<String>,
    contact_id: Option<i64>,
    responsible_user_id: Option<i64>,
    created_at: Timestamp,
    updated_at: Timestamp,
}

impl From<LegalCase> for CaseView {
    fn from(c: LegalCase) -> Self {
        Self {
            cause_value: c
                .cause_value_cents
                .map(|cents| Money::brl(cents).format_pt_br().trim_start_matches("R$ ").to_string()),
            id: c.id,
            case_type: c.case_type,
            title: c.title,
            status: c.status,
            case_number: c.case_number,
            court: c.court,
            court_unit: c.court_unit,
            district: c.district,
            state: c.state,
            instance: c.instance,
            phase: c.phase,
            practice_area: c.practice_area,
            subject: c.subject,
            opposing_party: c.opposing_party,
            cause_value_cents: c.cause_value_cents,
            opened_on: c.opened_on,
            closed_on: c.closed_on,
            description: c.description,
            contact_id: c.contact_id,
            responsible_user_id: c.responsible_user_id,
            created_at: c.created_at,
            updated_at: c.updated_at,
        }
    }
}

#[derive(Serialize)]
struct CaseRow {
    id: i64,
    title: String,
    case_type: String,
    case_number: Option<String>,
    subject: Option<String>,
    status: String,
    practice_area: Option<String>,
    court: Option<String>,
    client_name: Option<String>,
    responsible_name: Option<String>,
    updated_at: Timestamp,
}

#[derive(Serialize)]
struct ClientSummary {
    id: i64,
    name: String,
    email: Option<String>,
    phone: Option<String>,
}

#[derive(Serialize)]
struct PersonSummary {
    id: i64,
    name: String,
}

#[derive(Serialize)]
struct SelectOption {
    value: String,
    label: String,
}

#[derive(Serialize)]
struct DeadlineRow {
    id: i64,
    title: String,
    kind: String,
    soft_deadline: civil::Date,
    fatal_deadline: civil::Date,
    completed_at: Option<Timestamp>,
}

#[derive(Serialize)]
struct TaskRow {
    id: i64,
    title: String,
    status: String,
    area: String,
    due_on: Option<civil::Date>,
    assignee_name: Option<String>,
}

#[derive(Serialize)]
struct ActivityRow {
    id: i64,
    action: String,
    user_name: Option<String>,
    metadata: serde_json::Value,
    created_at: Timestamp,
}

async fn render_form(ctx: &FirmContext, legal_case: Option<LegalCase>) -> laravel::Result<Page> {
    let clients: Vec<PersonSummary> = Contact::query()
        .filter(Contact::firm_id.eq(ctx.firm.id))
        .order_by(Contact::name.asc())
        .order_by(Contact::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|c| PersonSummary { id: c.id, name: c.name })
        .collect();

    let mut members = firm_members(ctx.firm.id).await?;
    if let Some(current) = legal_case.as_ref().and_then(|c| c.responsible_user_id)
        && !members.iter().any(|m| m.id == current)
        && let Some(user) = User::find(current).await?
    {
        members.push(PersonSummary {
            id: user.id,
            name: format!("{} (inativo)", user.name),
        });
    }

    Ok(inertia::render(
        "Erp/Law/Cases/Form",
        props! {
            firm => ctx.firm.clone(),
            legal_case => legal_case.map(CaseView::from),
            clients => clients,
            members => members,
            practice_areas => practice_area_options(),
        },
    )
    .without_ssr())
}

async fn find_in_firm(firm_id: i64, case_id: i64) -> laravel::Result<LegalCase> {
    LegalCase::query()
        .filter(LegalCase::id.eq(case_id) & LegalCase::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

fn search_condition(firm_id: i64, term: &str) -> laravel::db::Condition {
    let matching_clients = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.contains(term))
        .select_column(Contact::id);

    let mut condition = LegalCase::title.contains(term)
        | LegalCase::case_number.contains(term)
        | LegalCase::subject.contains(term)
        | LegalCase::contact_id.is_in(matching_clients);
    if let Ok(number) = CnjNumber::parse(term) {
        condition |= LegalCase::case_number.eq(number.to_string());
    }

    condition
}

/// Active members of the firm, for the responsible lawyer select and filter.
async fn firm_members(firm_id: i64) -> laravel::Result<Vec<PersonSummary>> {
    let user_ids = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_id) & FirmUser::active.eq(true))
        .select_column(FirmUser::user_id);

    Ok(User::query()
        .filter(User::id.is_in(user_ids))
        .order_by(User::name.asc())
        .get()
        .await?
        .into_iter()
        .map(|u| PersonSummary { id: u.id, name: u.name })
        .collect())
}

async fn contact_names(firm_id: i64, ids: impl Iterator<Item = i64>) -> laravel::Result<HashMap<i64, String>> {
    let ids: Vec<i64> = ids.collect();
    Ok(Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .map(|c| (c.id, c.name))
        .collect())
}

async fn user_names(ids: impl Iterator<Item = i64>) -> laravel::Result<HashMap<i64, String>> {
    let ids: Vec<i64> = ids.collect();
    Ok(User::query()
        .filter(User::id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .map(|u| (u.id, u.name))
        .collect())
}

fn practice_area_options() -> Vec<SelectOption> {
    PRACTICE_AREAS
        .iter()
        .map(|(slug, title)| SelectOption {
            value: slug.to_string(),
            label: title.to_string(),
        })
        .collect()
}

fn changed_fields(before: &LegalCase, after: &LegalCase) -> Vec<&'static str> {
    let mut changed = Vec::new();
    let mut check = |name: &'static str, differs: bool| {
        if differs {
            changed.push(name);
        }
    };

    check("case_type", before.case_type != after.case_type);
    check("title", before.title != after.title);
    check("status", before.status != after.status);
    check("case_number", before.case_number != after.case_number);
    check("court", before.court != after.court);
    check("court_unit", before.court_unit != after.court_unit);
    check("district", before.district != after.district);
    check("state", before.state != after.state);
    check("instance", before.instance != after.instance);
    check("phase", before.phase != after.phase);
    check("practice_area", before.practice_area != after.practice_area);
    check("subject", before.subject != after.subject);
    check("opposing_party", before.opposing_party != after.opposing_party);
    check("cause_value_cents", before.cause_value_cents != after.cause_value_cents);
    check("opened_on", before.opened_on != after.opened_on);
    check("closed_on", before.closed_on != after.closed_on);
    check("description", before.description != after.description);
    check("contact_id", before.contact_id != after.contact_id);
    check(
        "responsible_user_id",
        before.responsible_user_id != after.responsible_user_id,
    );

    changed
}

fn show_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}")
}

fn today_in_sao_paulo() -> laravel::Result<civil::Date> {
    Ok(laravel::now().in_tz("America/Sao_Paulo")?.date())
}

/// CNJ unique number with Res. CNJ 65/2008 Anexo VIII check digits.
struct CnjNumberRule;

impl ValidationRule for CnjNumberRule {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let Some(value) = field.value.and_then(|v| v.as_str()) else {
            return Ok(());
        };

        match CnjNumber::parse(value) {
            Ok(_) => Ok(()),
            Err(CnjError::Format) => Err(field.reject("Informe o número CNJ no formato NNNNNNN-DD.AAAA.J.TR.OOOO.")),
            Err(CnjError::CheckDigits) => {
                Err(field
                    .reject("Número CNJ inválido: o dígito verificador não confere (Res. CNJ 65/2008, Anexo VIII)."))
            }
        }
    }
}

struct PracticeAreaRule;

impl ValidationRule for PracticeAreaRule {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match field.value.and_then(|v| v.as_str()) {
            Some(slug) if !is_practice_area(slug) => Err(field.reject("Escolha uma área de atuação válida.")),
            _ => Ok(()),
        }
    }
}

struct BrlAmountRule;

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

/// `closed_on` may not precede `opened_on`; skipped when either date is blank.
struct ClosedOnRule;

impl ValidationRule for ClosedOnRule {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let closed = field
            .value
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<civil::Date>().ok());
        let opened = field
            .get("opened_on")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<civil::Date>().ok());

        match (opened, closed) {
            (Some(opened), Some(closed)) if closed < opened => {
                Err(field.reject("A data de encerramento deve ser igual ou posterior à data de abertura."))
            }
            _ => Ok(()),
        }
    }
}
