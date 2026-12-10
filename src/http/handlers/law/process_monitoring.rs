//! "Andamentos" and "Monitoramento" (#70, ADR 0073): court movements of the firm's own cases, fetched from an aggregator.
//! `/erp/juridico/monitoramento` (permission `monitoramento.gerir`) enables and disables monitoring per case; the case
//! page lists the movements and lets a member with `law.cases.manage` mark them as read or triaged. Everything sits
//! behind the case's visibility rules: a case the user may not see is a plain 404, for every route here.
//! Triage never creates a deadline; it only records the human decision (the deadline engine stays manual, ADR 0011).

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::container::Inject;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::config::services::ProcessMonitoring as ProcessMonitoringConfig;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{LegalCase, LegalCasePolicy, ProcessMonitorPolicy, User};
use crate::services::process_monitoring::{self, Handling, MonitorView, MovementView, ProcessSourceOverride};

const INDEX_PATH: &str = "/erp/juridico/monitoramento";
const SECTION_LIMIT: i64 = 100;

#[laravel::input]
#[validate(authenticated)]
pub struct EnableInput {
    pub legal_case_id: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RevisionInput {
    pub revision: String,
}

#[derive(Serialize)]
struct MonitorRow {
    #[serde(flatten)]
    monitor: MonitorView,
    case_label: String,
}

#[derive(Serialize)]
struct CaseOption {
    id: i64,
    label: String,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    config: Section<ProcessMonitoringConfig>,
    over: Inject<ProcessSourceOverride>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ProcessMonitorPolicy::manage, ctx.firm.id).await?;
    let configured = process_monitoring::resolve_source(&over, &config)?.is_some();

    let monitors = process_monitoring::monitors_visible_to(user.id, ctx.firm.id).await?;
    let ids: Vec<i64> = monitors.iter().map(|monitor| monitor.legal_case_id).collect();
    let labels = process_monitoring::case_titles(user.id, ctx.firm.id, &ids).await?;
    let rows: Vec<MonitorRow> = monitors
        .into_iter()
        .map(|monitor| MonitorRow {
            case_label: labels.get(&monitor.legal_case_id).cloned().unwrap_or_default(),
            monitor,
        })
        .collect();
    let candidates: Vec<CaseOption> = process_monitoring::candidate_cases(user.id, ctx.firm.id)
        .await?
        .into_iter()
        .map(|(id, label)| CaseOption { id, label })
        .collect();

    Ok(inertia::render(
        "Erp/Law/Monitoramento/Index",
        props! {
            firm => ctx.firm,
            monitors => rows,
            candidates => candidates,
            configured => configured,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn enable(
    Authenticated(user): Authenticated<User>,
    config: Section<ProcessMonitoringConfig>,
    over: Inject<ProcessSourceOverride>,
    Valid(input): Valid<EnableInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ProcessMonitorPolicy::manage, ctx.firm.id).await?;
    let case_id = input
        .legal_case_id
        .trim()
        .parse::<i64>()
        .map_err(|_| process_monitoring::invalid("legal_case_id", "Selecione um processo."))?;
    // Hidden, sealed-to-this-user and foreign cases are all the same 404.
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    let source = process_monitoring::resolve_source(&over, &config)?.ok_or_else(|| {
        laravel::abort_with(
            422,
            "Monitoramento não configurado. Peça à administração para configurar o provedor.",
        )
    })?;
    process_monitoring::enable(ctx.firm.id, user.id, &legal_case, source.key()).await?;
    Ok(Redirect::to(INDEX_PATH).with(
        "status",
        "Monitoramento ligado. A primeira verificação acontece no próximo ciclo diário.",
    ))
}

pub async fn disable(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<RevisionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ProcessMonitorPolicy::manage, ctx.firm.id).await?;
    let case_id = process_monitoring::monitor_case_id(ctx.firm.id, id).await?;
    LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    let revision = parse_revision(&input.revision)?;
    process_monitoring::deactivate(ctx.firm.id, user.id, id, revision).await?;
    Ok(Redirect::to(INDEX_PATH).with("status", "Monitoramento desligado."))
}

pub async fn read(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
    Valid(input): Valid<RevisionInput>,
) -> laravel::Result<Redirect> {
    handle(user, case_id, id, input, Handling::Read, "Andamento marcado como lido.").await
}

pub async fn triage(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
    Valid(input): Valid<RevisionInput>,
) -> laravel::Result<Redirect> {
    handle(
        user,
        case_id,
        id,
        input,
        Handling::Triage,
        "Andamento triado. Se houver prazo, registre-o na tela de prazos: nada é criado automaticamente.",
    )
    .await
}

async fn handle(
    user: User,
    case_id: i64,
    id: i64,
    input: RevisionInput,
    handling: Handling,
    message: &'static str,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;
    let revision = parse_revision(&input.revision)?;
    process_monitoring::handle_movement(ctx.firm.id, legal_case.id, user.id, id, revision, handling).await?;
    Ok(Redirect::to(format!("/erp/juridico/cases/{case_id}")).with("status", message))
}

/// The `process_monitoring` prop of the case page. The caller has already proved the case is visible and viewable.
#[derive(Serialize)]
pub struct DossierSection {
    configured: bool,
    monitor: Option<MonitorView>,
    movements: Vec<MovementView>,
    can_handle: bool,
    can_manage: bool,
}

pub async fn dossier_section(
    user: &User,
    legal_case: &LegalCase,
    config: &ProcessMonitoringConfig,
    over: &ProcessSourceOverride,
) -> laravel::Result<DossierSection> {
    let configured = process_monitoring::resolve_source(over, config)?.is_some();
    let (monitor, movements) =
        match process_monitoring::case_section(legal_case.firm_id, legal_case.id, SECTION_LIMIT).await? {
            Some((monitor, movements)) => (Some(monitor), movements),
            None => (None, Vec::new()),
        };
    Ok(DossierSection {
        configured,
        monitor,
        movements,
        can_handle: LegalCasePolicy::update(user, legal_case).await,
        can_manage: ProcessMonitorPolicy::manage(user, legal_case.firm_id).await,
    })
}

fn parse_revision(value: &str) -> laravel::Result<i64> {
    value
        .trim()
        .parse::<i64>()
        .map_err(|_| laravel::abort_with(409, "Recarregue a página e tente novamente."))
}
