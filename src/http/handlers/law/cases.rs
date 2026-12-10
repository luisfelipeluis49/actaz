//! Case registry and dossier (Jurídico, #23). Behaviour spec: `docs/domain/cases.md`.

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use laravel::validation::{Field, InvalidInput, RuleError, ValidatesRequest, ValidationRule};
use serde::Serialize;
use serde_json::json;

use crate::http::handlers::law::confidentiality::{self, Confidentiality};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::confidentiality::level_rank;
use crate::models::follow_up::CANCEL_CASE_OPENED;
use crate::models::legal_case::{CASE_TYPE_EXTRAJUDICIAL, CASE_TYPE_JUDICIAL, CaseText};
use crate::models::sealed_case_view::{SURFACE_CASE_EDIT, SURFACE_DOSSIER};
use crate::models::{
    ActivityLog, ConfidentialAccessLog, Contact, Deadline, FirmSecurityPolicy, FirmUser, LEVEL_CONFIDENCIAL,
    LEVEL_NORMAL, LEVEL_SIGILOSO, LegalCase, LegalCasePolicy, SealedCaseView, Task, User, record_activity,
};
use crate::services::follow_ups::{self, Scope};
use crate::support::blind_index::cnj_index;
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
    /// Segredo de justiça (#28). Honoured only for `law.cases.sealed.manage`; others keep the stored value.
    #[serde(default)]
    pub is_sealed: bool,
    #[validate(one_of("normal", "confidencial", "sigiloso"))]
    pub confidentiality_level: Option<String>,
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

    let mut condition = LegalCase::visible_to(user.id, ctx.firm.id);
    let term = filters.q.trim();
    if !term.is_empty() {
        condition &= search_condition(ctx.firm.id, term)?;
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
    let cases = page.map(|c| {
        let confidentiality_level = c.effective_confidentiality_level().to_string();
        let text = c.text();
        CaseRow {
            client_name: c.contact_id.and_then(|id| client_names.get(&id).cloned()),
            responsible_name: c.responsible_user_id.and_then(|id| user_names.get(&id).cloned()),
            id: c.id,
            title: text.title,
            case_type: c.case_type,
            case_number: text.case_number,
            subject: text.subject,
            is_sealed: c.is_sealed,
            confidentiality_level,
            status: c.status,
            practice_area: c.practice_area,
            court: c.court,
            updated_at: c.updated_at,
        }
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

    render_form(&user, &ctx, None).await
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CaseInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalCasePolicy::create, ctx.firm.id).await?;

    let can_seal = LegalCasePolicy::manage_sealed(&user, ctx.firm.id).await;
    let requested_level = input.confidentiality_level.clone();
    let sealed = can_seal && (input.is_sealed || requested_level.as_deref() == Some(LEVEL_SIGILOSO));
    let confidentiality_level = if sealed {
        LEVEL_SIGILOSO.to_string()
    } else if let Some(level) = requested_level.filter(|l| l == LEVEL_NORMAL || l == LEVEL_CONFIDENCIAL) {
        level
    } else {
        FirmSecurityPolicy::default_case_level(ctx.firm.id).await?
    };
    let attrs = CaseAttributes::resolve(input, ctx.firm.id, None).await?;
    let stored = attrs.text.stored(ctx.firm.id, sealed)?;
    let legal_case = db::transaction(async |_| {
        let legal_case = create!(LegalCase {
            firm_id: ctx.firm.id,
            is_sealed: sealed,
            confidentiality_level: confidentiality_level.clone(),
            sealed_text: stored.sealed_text,
            case_type: attrs.case_type,
            title: stored.title,
            status: attrs.status,
            case_number: stored.case_number,
            court: attrs.court,
            court_unit: attrs.court_unit,
            district: attrs.district,
            state: attrs.state,
            instance: attrs.instance,
            phase: attrs.phase,
            practice_area: attrs.practice_area,
            subject: stored.subject,
            opposing_party: stored.opposing_party,
            cause_value_cents: attrs.cause_value_cents,
            opened_on: attrs.opened_on,
            closed_on: attrs.closed_on,
            description: stored.description,
            contact_id: attrs.contact_id,
            responsible_user_id: attrs.responsible_user_id,
            case_number_index: stored.case_number_index,
        })
        .await?;
        if sealed || confidentiality_level == LEVEL_CONFIDENCIAL {
            legal_case.add_initial_members(user.id).await?;
        }
        if !sealed {
            let _ = laravel::queue::dispatch(crate::jobs::IndexRagSource {
                firm_id: ctx.firm.id,
                source_type: crate::models::rag_chunk::SOURCE_LEGAL_CASE.to_string(),
                source_id: legal_case.id,
            })
            .await;
        }

        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "legal_case.created",
            Some(SUBJECT_TYPE),
            Some(legal_case.id),
            json!({ "case_type": legal_case.case_type, "status": legal_case.status }),
        )
        .await?;
        if sealed {
            log_sealing(ctx.firm.id, user.id, legal_case.id, true).await?;
        }
        if let Some(contact_id) = legal_case.contact_id {
            follow_ups::cancel_open(
                ctx.firm.id,
                Scope::Contact(contact_id),
                CANCEL_CASE_OPENED,
                Some(user.id),
            )
            .await?;
        }
        Ok(legal_case)
    })
    .await?;

    Ok(Redirect::to(show_path(legal_case.id)).with("status", "Caso cadastrado com sucesso."))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    process_config: laravel::config::Section<crate::config::services::ProcessMonitoring>,
    process_override: laravel::container::Inject<crate::services::process_monitoring::ProcessSourceOverride>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    SealedCaseView::record(user.id, &legal_case, SURFACE_DOSSIER).await?;
    if !legal_case.is_sealed && legal_case.confidentiality_level == LEVEL_CONFIDENCIAL {
        ConfidentialAccessLog::record_case_open(ctx.firm.id, legal_case.id, user.id, None).await?;
    }

    let client = match legal_case.contact_id {
        Some(id) => {
            db::table("contacts")
                .select(["id", "name", "email", "phone"])
                .filter(Contact::id.eq(id) & Contact::firm_id.eq(ctx.firm.id))
                .first::<ClientSummary>()
                .await?
        }
        None => None,
    };
    let responsible = match legal_case.responsible_user_id {
        Some(id) => User::find(id).await?.map(|u| PersonSummary { id: u.id, name: u.name }),
        None => None,
    };

    let under_review = crate::models::PublicationReview::pending_by_deadline(ctx.firm.id).await?;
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
            cancelled_at: d.cancelled_at,
            publication_review_id: under_review.get(&d.id).copied(),
            portal_visible: d.portal_visible,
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

    let confidentiality: Confidentiality = confidentiality::for_case(&user, &legal_case).await?;

    let court_events = super::court_events::dossier_section(&user, &legal_case).await?;
    let stall_periods = super::case_stall_periods::dossier_section(&user, &legal_case).await?;
    let can_log_expenses = crate::models::CaseExpensePolicy::log(&user, ctx.firm.id).await;
    let can_view_fees = crate::models::FinancePolicy::view(&user, ctx.firm.id).await;
    let can_validate_documents = crate::models::DocumentRequirementPolicy::manage(&user, ctx.firm.id).await;
    let (document_requirements, case_contacts, case_vault_documents) =
        super::document_requirements::dossier_section(&user, &legal_case).await?;
    let ai_validation_enabled = crate::services::agent_runtime::effective_erp_ai_enabled(
        laravel::config().section::<crate::config::services::Gemini>(),
        Some(&ctx.firm),
    );
    let can_manage_portal = crate::models::PortalAccessPolicy::manage(&user, ctx.firm.id).await;
    // Court movements (#70): boxed, because this handler's future is already large.
    let process_monitoring = Box::pin(super::process_monitoring::dossier_section(
        &user,
        &legal_case,
        &process_config,
        &process_override,
    ))
    .await?;
    let portal_publications = if !legal_case.is_sealed {
        crate::models::Publication::query()
            .filter(
                crate::models::Publication::firm_id.eq(ctx.firm.id)
                    & crate::models::Publication::legal_case_id.eq(Some(legal_case.id)),
            )
            .order_by(crate::models::Publication::availability_date.desc())
            .order_by(crate::models::Publication::id.desc())
            .limit(30)
            .get()
            .await?
            .into_iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "availability_date": p.availability_date,
                    "document_type": p.document_type,
                    "portal_visible": p.portal_visible,
                    "portal_summary": p.portal_summary_encrypted.as_ref().map(|s| s.as_str().to_string()),
                    "portal_summary_approved_at": p.portal_summary_approved_at,
                })
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let portal_enabled = legal_case.portal_enabled;
    let portal_status_summary = legal_case
        .portal_status_summary_encrypted
        .as_ref()
        .map(|s| s.as_str().to_string());
    Ok(inertia::render(
        "Erp/Law/Cases/Show",
        props! {
            firm => ctx.firm,
            can_manage_portal => can_manage_portal,
            portal_enabled => portal_enabled,
            portal_status_summary => portal_status_summary,
            portal_publications => portal_publications,
            confidentiality => confidentiality,
            can_manage => LegalCasePolicy::update(&user, &legal_case).await,
            can_log_expenses => can_log_expenses,
            can_view_fees => can_view_fees,
            can_validate_documents => can_validate_documents,
            ai_validation_enabled => ai_validation_enabled,
            document_expected_kinds => super::document_requirements::expected_kind_options(),
            document_requirements => document_requirements,
            case_contacts => case_contacts,
            case_vault_documents => case_vault_documents,
            practice_areas => practice_area_options(),
            legal_case => CaseView::from(legal_case),
            client => client,
            responsible => responsible,
            deadlines => deadlines,
            tasks => tasks,
            activity => activity,
            court_events => court_events,
            stall_periods => stall_periods,
            process_monitoring => process_monitoring,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn edit(Authenticated(user): Authenticated<User>, Params(case_id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;
    SealedCaseView::record(user.id, &legal_case, SURFACE_CASE_EDIT).await?;
    if !legal_case.is_sealed && legal_case.confidentiality_level == LEVEL_CONFIDENCIAL {
        ConfidentialAccessLog::record_case_open(ctx.firm.id, legal_case.id, user.id, Some("case_edit")).await?;
    }

    render_form(&user, &ctx, Some(legal_case)).await
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<CaseInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    let can_seal = LegalCasePolicy::manage_sealed(&user, ctx.firm.id).await;
    let sealed = if can_seal {
        input.is_sealed
    } else {
        legal_case.is_sealed
    };
    // Lifting the secrecy has its own two-step flow (#105, #81 F6): record the decision, then confirm the release.
    if legal_case.is_sealed && !sealed {
        let mut errors = InvalidInput::new();
        errors.add(
            "is_sealed".to_string(),
            "Para retirar o sigilo, registre o levantamento no painel “Sigilo e credenciais” do processo.".to_string(),
        );
        return Err(errors.into());
    }
    let attrs = CaseAttributes::resolve(input, ctx.firm.id, legal_case.responsible_user_id).await?;
    let before = legal_case.clone();
    db::transaction(async |tx| {
        update!(legal_case {
            case_type: attrs.case_type,
            status: attrs.status,
            court: attrs.court,
            court_unit: attrs.court_unit,
            district: attrs.district,
            state: attrs.state,
            instance: attrs.instance,
            phase: attrs.phase,
            practice_area: attrs.practice_area,
            cause_value_cents: attrs.cause_value_cents,
            opened_on: attrs.opened_on,
            closed_on: attrs.closed_on,
            contact_id: attrs.contact_id,
            responsible_user_id: attrs.responsible_user_id,
        })
        .await?;
        legal_case.write_text(attrs.text, sealed).await?;
        if before.contact_id != legal_case.contact_id {
            db::query!(
                "UPDATE legal_cases
                 SET portal_enabled = false, portal_status_summary_encrypted = NULL
                 WHERE firm_id = {ctx.firm.id} AND id = {legal_case.id}"
            )
            .update()
            .await?;
            legal_case.portal_enabled = false;
            legal_case.portal_status_summary_encrypted = None;
            crate::services::portal::disable_for_sealed_case(ctx.firm.id, legal_case.id).await?;
        }
        if sealed && !before.is_sealed {
            legal_case.add_initial_members(user.id).await?;
        }
        if sealed != before.is_sealed {
            log_sealing(ctx.firm.id, user.id, legal_case.id, sealed).await?;
        }
        // Unsealing turned strict secrecy off (#99, `LegalCase::write_text`).
        if before.strict_seal && !legal_case.strict_seal {
            super::strict_seals::log_strict_seal(ctx.firm.id, user.id, legal_case.id, false).await?;
        }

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
        if before.status != legal_case.status || before.closed_on != legal_case.closed_on {
            crate::services::ged::recompute_case_documents_retention_in(
                tx,
                ctx.firm.id,
                legal_case.id,
                &legal_case.status,
                legal_case.closed_on,
            )
            .await?;
        }
        if let Some(contact_id) = legal_case.contact_id {
            follow_ups::cancel_open(
                ctx.firm.id,
                Scope::Contact(contact_id),
                CANCEL_CASE_OPENED,
                Some(user.id),
            )
            .await?;
        }
        Ok(())
    })
    .await?;

    Ok(Redirect::to(show_path(legal_case.id)).with("status", "Caso atualizado com sucesso."))
}

/// Validated form values after firm checks and normalization.
struct CaseAttributes {
    case_type: String,
    /// Title, CNJ number, subject, opposing party and description: encrypted when the case is sealed.
    text: CaseText,
    status: String,
    court: Option<String>,
    court_unit: Option<String>,
    district: Option<String>,
    state: Option<String>,
    instance: Option<String>,
    phase: Option<String>,
    practice_area: Option<String>,
    cause_value_cents: Option<i64>,
    opened_on: Option<civil::Date>,
    closed_on: Option<civil::Date>,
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
        // The closing date is only what the user entered: closing or archiving never fills it in.
        let closed_on = input.closed_on;

        Ok(Self {
            text: CaseText {
                title: input.title,
                case_number: judicial_only(case_number),
                subject: input.subject,
                opposing_party: input.opposing_party,
                description: input.description,
            },
            court: judicial_only(input.court),
            court_unit: judicial_only(input.court_unit),
            district: judicial_only(input.district),
            state: judicial_only(input.state),
            instance: judicial_only(input.instance),
            phase: judicial_only(input.phase),
            case_type: if judicial {
                CASE_TYPE_JUDICIAL.to_string()
            } else {
                CASE_TYPE_EXTRAJUDICIAL.to_string()
            },
            status: input.status,
            practice_area: input.practice_area,
            cause_value_cents: input.cause_value.as_deref().and_then(parse_brl_cents),
            opened_on: input.opened_on,
            closed_on,
            contact_id: input.contact_id,
            responsible_user_id: input.responsible_user_id,
        })
    }
}

/// Case fields sent to pages, only for cases the user may see. Fee columns stay server-side.
#[derive(Serialize)]
struct CaseView {
    id: i64,
    is_sealed: bool,
    confidentiality_level: String,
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
    /// Outcome (#71): the form posts back `revision` for the stale-tab check.
    outcome: Option<String>,
    outcome_at: Option<civil::Date>,
    outcome_amount: Option<String>,
    revision: i64,
    created_at: Timestamp,
    updated_at: Timestamp,
}

impl From<LegalCase> for CaseView {
    fn from(c: LegalCase) -> Self {
        let text = c.text();
        Self {
            is_sealed: c.is_sealed,
            confidentiality_level: c.effective_confidentiality_level().to_string(),
            cause_value: c
                .cause_value_cents
                .map(|cents| Money::brl(cents).format_pt_br().trim_start_matches("R$ ").to_string()),
            id: c.id,
            case_type: c.case_type,
            title: text.title,
            status: c.status,
            case_number: text.case_number,
            court: c.court,
            court_unit: c.court_unit,
            district: c.district,
            state: c.state,
            instance: c.instance,
            phase: c.phase,
            practice_area: c.practice_area,
            subject: text.subject,
            opposing_party: text.opposing_party,
            cause_value_cents: c.cause_value_cents,
            opened_on: c.opened_on,
            closed_on: c.closed_on,
            description: text.description,
            contact_id: c.contact_id,
            responsible_user_id: c.responsible_user_id,
            outcome_amount: c
                .outcome_amount_cents
                .map(|cents| Money::brl(cents).format_pt_br().trim_start_matches("R$ ").to_string()),
            outcome: c.outcome,
            outcome_at: c.outcome_at,
            revision: c.revision,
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
    is_sealed: bool,
    confidentiality_level: String,
    status: String,
    practice_area: Option<String>,
    court: Option<String>,
    client_name: Option<String>,
    responsible_name: Option<String>,
    updated_at: Timestamp,
}

#[derive(db::FromRow, Serialize)]
struct ClientSummary {
    id: i64,
    name: String,
    email: Option<String>,
    phone: Option<String>,
}

#[derive(db::FromRow, Serialize)]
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
    /// Cancelled after a publication review (#91).
    cancelled_at: Option<Timestamp>,
    /// Pending publication review (#91): the source publication was cancelled or changed.
    publication_review_id: Option<i64>,
    portal_visible: bool,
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

async fn render_form(user: &User, ctx: &FirmContext, legal_case: Option<LegalCase>) -> laravel::Result<Page> {
    let clients = db::table("contacts")
        .select(["id", "name"])
        .filter(Contact::firm_id.eq(ctx.firm.id))
        .order_by(Contact::name.asc())
        .order_by(Contact::id.asc())
        .get::<PersonSummary>()
        .await?;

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
            can_manage_sealed => LegalCasePolicy::manage_sealed(user, ctx.firm.id).await,
        },
    )
    .without_ssr())
}

/// Text search on the plain columns. A sealed case's text is ciphertext, so it matches only through the exact
/// CNJ number's blind index (and its client's name).
fn search_condition(firm_id: i64, term: &str) -> laravel::Result<laravel::db::Condition> {
    let matching_clients = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.contains(term))
        .select_column(Contact::id);

    let plain_text =
        LegalCase::title.contains(term) | LegalCase::case_number.contains(term) | LegalCase::subject.contains(term);
    let mut condition = (LegalCase::is_sealed.eq(false) & plain_text) | LegalCase::contact_id.is_in(matching_clients);
    if let Ok(number) = CnjNumber::parse(term) {
        condition |= LegalCase::case_number.eq(number.to_string());
        condition |= LegalCase::case_number_index.eq(cnj_index(firm_id, &number)?);
    }

    Ok(condition)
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
    Ok(db::table("contacts")
        .select(["id", "name"])
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.is_in(ids))
        .get::<PersonSummary>()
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

/// Names of changed fields, comparing the real text (decrypted for sealed cases). Never values (#28).
fn changed_fields(before: &LegalCase, after: &LegalCase) -> Vec<&'static str> {
    let (old, new) = (before.text(), after.text());
    let mut changed = Vec::new();
    let mut check = |name: &'static str, differs: bool| {
        if differs {
            changed.push(name);
        }
    };

    check("case_type", before.case_type != after.case_type);
    check("title", old.title != new.title);
    check("status", before.status != after.status);
    check("case_number", old.case_number != new.case_number);
    check("court", before.court != after.court);
    check("court_unit", before.court_unit != after.court_unit);
    check("district", before.district != after.district);
    check("state", before.state != after.state);
    check("instance", before.instance != after.instance);
    check("phase", before.phase != after.phase);
    check("practice_area", before.practice_area != after.practice_area);
    check("subject", old.subject != new.subject);
    check("opposing_party", old.opposing_party != new.opposing_party);
    check("cause_value_cents", before.cause_value_cents != after.cause_value_cents);
    check("opened_on", before.opened_on != after.opened_on);
    check("closed_on", before.closed_on != after.closed_on);
    check("description", old.description != new.description);
    check("contact_id", before.contact_id != after.contact_id);
    check(
        "responsible_user_id",
        before.responsible_user_id != after.responsible_user_id,
    );

    changed
}

async fn log_sealing(firm_id: i64, user_id: i64, case_id: i64, sealed: bool) -> laravel::Result<()> {
    let action = if sealed {
        "legal_case.sealed"
    } else {
        "legal_case.unsealed"
    };
    record_activity(
        Some(firm_id),
        Some(user_id),
        action,
        Some(SUBJECT_TYPE),
        Some(case_id),
        json!({}),
    )
    .await?;
    Ok(())
}

fn show_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}")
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

pub(super) struct BrlAmountRule;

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

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateCaseConfidentialityInput {
    #[validate(required, one_of("normal", "confidencial"))]
    pub confidentiality_level: String,
    #[validate(max_length(500))]
    pub reason: Option<String>,
}

pub async fn update_confidentiality(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<UpdateCaseConfidentialityInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    if legal_case.is_sealed {
        let mut errors = InvalidInput::new();
        errors.add(
            "confidentiality_level".to_string(),
            "Para alterar o sigilo de um processo em segredo de justiça, use o fluxo de levantamento de sigilo."
                .to_string(),
        );
        return Err(errors.into());
    }

    let current = legal_case.confidentiality_level.clone();
    let target = input.confidentiality_level.clone();
    if current == target {
        return Ok(Redirect::to(show_path(legal_case.id)));
    }

    let reason = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_string);

    if level_rank(&target) < level_rank(&current) && reason.is_none() {
        let mut errors = InvalidInput::new();
        errors.add(
            "reason".to_string(),
            "Informe o motivo para reduzir o nível de confidencialidade.".to_string(),
        );
        return Err(errors.into());
    }

    db::transaction(async |_| {
        update!(legal_case {
            confidentiality_level: target.clone(),
        })
        .await?;
        if target == LEVEL_CONFIDENCIAL {
            legal_case.add_initial_members(user.id).await?;
        }
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "legal_case.confidentiality_changed",
            Some(SUBJECT_TYPE),
            Some(legal_case.id),
            json!({
                "from": current,
                "to": target,
                "reason": reason,
            }),
        )
        .await?;
        Ok(())
    })
    .await?;

    Ok(Redirect::to(show_path(legal_case.id)).with("status", "Nível de confidencialidade atualizado."))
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
