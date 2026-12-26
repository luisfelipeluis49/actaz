//! Domicílio communications: the list (metadata only, J2), one communication's page, and linking it to a case and to
//! the DJEN publication of the same act (#103 F3). Linked communications follow their case's visibility (#28).

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use serde::Serialize;
use serde_json::json;

use super::{communication_path, field_error};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::domicilio::{
    DomicilioClient, DomicilioCommunication, DomicilioPolicy, DomicilioRepresentative, OUTCOME_PENDING,
    SUBJECT_COMMUNICATION, UNREADABLE_PROCESS, confirmation_text, type_label,
};
use crate::models::{Deadline, LegalCase, Publication, User, record_activity};
use crate::services::domicilio::outcomes;
use crate::support::cnj::CnjNumber;
use crate::support::lenient_encrypted::UNREADABLE_TEXT;

/// Shown instead of the process number of an unlinked communication the court flagged as sealed.
pub const SEALED_NUMBER: &str = "Processo em segredo de justiça";

#[derive(Serialize)]
pub struct CommunicationRow {
    pub id: i64,
    pub client_id: i64,
    pub client_name: String,
    pub legal_case_id: Option<i64>,
    pub case_title: Option<String>,
    pub case_number: String,
    pub communication_type: String,
    pub type_label: &'static str,
    pub court_name: Option<String>,
    pub court_unit: Option<String>,
    pub sent_on: civil::Date,
    pub ciencia_due_on: Option<civil::Date>,
    pub portal_status: String,
    pub outcome: String,
    pub alert_kind: Option<String>,
    pub suggested_task_due_on: Option<civil::Date>,
    pub task_id: Option<i64>,
    pub deadline_id: Option<i64>,
    pub fatal_deadline: Option<civil::Date>,
    /// The deadline was cancelled: its date is not in force (#519).
    pub deadline_cancelled: bool,
    pub opened_at: Option<Timestamp>,
}

/// The communications this user may see (unlinked ones and those of visible cases), newest first, optionally for
/// one client. Case text goes through `LegalCase::text` only.
pub async fn rows(
    user: &User,
    firm_id: i64,
    client_id: Option<i64>,
    can_manage: bool,
) -> laravel::Result<Vec<CommunicationRow>> {
    let mut query = DomicilioCommunication::query().filter(DomicilioCommunication::visible_to(user.id, firm_id));
    if let Some(client_id) = client_id {
        query = query.filter(DomicilioCommunication::domicilio_client_id.eq(client_id));
    }
    let communications = query
        .order_by(DomicilioCommunication::sent_on.desc())
        .order_by(DomicilioCommunication::id.desc())
        .limit(300)
        .get()
        .await?;

    let lookups = RowLookups::load(user, firm_id, &communications).await?;
    Ok(communications
        .into_iter()
        .map(|c| communication_row(c, &lookups, can_manage))
        .collect())
}

/// Client names, visible cases and fatal deadlines the listed communications refer to.
struct RowLookups {
    clients: HashMap<i64, String>,
    cases: HashMap<i64, LegalCase>,
    /// The fatal date, and whether the deadline was cancelled.
    deadlines: HashMap<i64, (civil::Date, bool)>,
}

impl RowLookups {
    async fn load(user: &User, firm_id: i64, communications: &[DomicilioCommunication]) -> laravel::Result<Self> {
        let clients = DomicilioClient::query()
            .filter(DomicilioClient::firm_id.eq(firm_id))
            .get()
            .await?
            .into_iter()
            .map(|c| (c.id, c.legal_name))
            .collect();
        let case_ids: Vec<i64> = communications.iter().filter_map(|c| c.legal_case_id).collect();
        let cases = LegalCase::query()
            .filter(LegalCase::id.is_in(&case_ids) & LegalCase::visible_to(user.id, firm_id))
            .get()
            .await?
            .into_iter()
            .map(|c| (c.id, c))
            .collect();
        let deadline_ids: Vec<i64> = communications.iter().filter_map(|c| c.deadline_id).collect();
        let deadlines = Deadline::query()
            .filter(Deadline::id.is_in(&deadline_ids) & Deadline::firm_id.eq(firm_id))
            .get()
            .await?
            .into_iter()
            .map(|d| (d.id, (d.fatal_deadline, d.cancelled_at.is_some())))
            .collect();
        Ok(Self {
            clients,
            cases,
            deadlines,
        })
    }
}

fn communication_row(c: DomicilioCommunication, lookups: &RowLookups, can_manage: bool) -> CommunicationRow {
    let case = c.legal_case_id.and_then(|id| lookups.cases.get(&id));
    let deadline = c.deadline_id.and_then(|id| lookups.deadlines.get(&id).copied());
    CommunicationRow {
        id: c.id,
        client_id: c.domicilio_client_id,
        client_name: lookups.clients.get(&c.domicilio_client_id).cloned().unwrap_or_default(),
        legal_case_id: c.legal_case_id,
        case_title: case.map(|c| c.text().title),
        case_number: number_for(&c, case, can_manage),
        type_label: type_label(&c.communication_type),
        communication_type: c.communication_type,
        court_name: c.court_name,
        court_unit: c.court_unit,
        sent_on: c.sent_on,
        ciencia_due_on: c.ciencia_due_on,
        portal_status: c.portal_status,
        outcome: c.outcome,
        alert_kind: c.alert_kind,
        suggested_task_due_on: c.suggested_task_due_on,
        task_id: c.task_id,
        deadline_id: c.deadline_id,
        fatal_deadline: deadline.map(|(fatal, _)| fatal),
        deadline_cancelled: deadline.is_some_and(|(_, cancelled)| cancelled),
        opened_at: c.opened_at,
    }
}

/// The linked case's number (through `LegalCase::text`), else the listed number, masked when the court flagged the
/// process as sealed and the user does not manage the Domicílio. The listed number also stands in for one of the case that
/// no key opens (#519).
fn number_for(communication: &DomicilioCommunication, case: Option<&LegalCase>, can_manage: bool) -> String {
    if let Some(Ok(text)) = case.map(LegalCase::real_text) {
        return text.case_number.unwrap_or_default();
    }
    if communication.sealed_at_source && !can_manage {
        return SEALED_NUMBER.to_string();
    }
    let Ok(process) = communication.process_number() else {
        return UNREADABLE_TEXT.to_string();
    };
    CnjNumber::parse(process).map_or_else(|_| process.to_string(), |n| n.to_string())
}

#[derive(Serialize)]
struct CaseOption {
    id: i64,
    title: String,
}

#[derive(Serialize)]
struct PublicationOption {
    id: i64,
    availability_date: civil::Date,
    tribunal: String,
}

fn content_links(communication: &DomicilioCommunication) -> Option<serde_json::Value> {
    let content = communication.opened_content().ok().flatten()?;
    Some(json!({ "links": content.links, "additional_links": content.additional_links }))
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let communication = DomicilioCommunication::find_visible(user.id, ctx.firm.id, id).await?;
    user.authorize(DomicilioPolicy::view, &communication).await?;
    let client = DomicilioClient::find_for_firm(ctx.firm.id, communication.domicilio_client_id).await?;
    let can_manage = DomicilioPolicy::manage(&user, ctx.firm.id).await;
    let can_work = DomicilioPolicy::work(&user, &communication).await;

    let legal_case = record_case_view(&user, ctx.firm.id, &communication).await?;
    let open_blockers = open_blockers(&user, &client, &communication).await?;
    let cases = case_options(&user, ctx.firm.id, can_work).await?;
    let publications = match &legal_case {
        Some(case) if can_work => publication_options(ctx.firm.id, case.id).await?,
        _ => Vec::new(),
    };
    let deadline = linked_deadline(ctx.firm.id, communication.deadline_id).await?;
    let row = rows(&user, ctx.firm.id, Some(client.id), can_manage)
        .await?
        .into_iter()
        .find(|r| r.id == communication.id);

    Ok(inertia::render(
        "Erp/Law/Domicilio/Communication",
        props! {
            firm => ctx.firm,
            communication => row,
            client => client_summary(&client),
            details => communication_details(&communication),
            content => content_links(&communication),
            content_unreadable => communication.opened_content().is_err(),
            deadline => deadline,
            confirmation_text => confirmation_text(&client, &communication),
            open_blockers => open_blockers,
            cases => cases,
            publications => publications,
            can_work => can_work,
        },
    )
    .without_ssr())
}

async fn record_case_view(
    user: &User,
    firm_id: i64,
    communication: &DomicilioCommunication,
) -> laravel::Result<Option<LegalCase>> {
    let Some(case_id) = communication.legal_case_id else {
        return Ok(None);
    };
    let case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    crate::models::SealedCaseView::record(user.id, &case, "domicilio_communication").await?;
    Ok(Some(case))
}

fn client_summary(client: &DomicilioClient) -> serde_json::Value {
    json!({
        "id": client.id,
        "legal_name": client.legal_name,
        "cnpj": client.formatted_cnpj(),
        "legal_nature": client.legal_nature,
    })
}

fn communication_details(communication: &DomicilioCommunication) -> serde_json::Value {
    json!({
        "intimation_kind": communication.intimation_kind,
        "personal": communication.personal,
        "term_length": communication.term_length,
        "term_unit": communication.term_unit,
        "portal_ciencia_on": communication.portal_ciencia_on,
        "djen_publication_id": communication.djen_publication_id,
    })
}

async fn case_options(user: &User, firm_id: i64, can_work: bool) -> laravel::Result<Vec<CaseOption>> {
    if !can_work {
        return Ok(Vec::new());
    }
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user.id, firm_id))
        .get()
        .await?;
    let mut cases: Vec<CaseOption> = cases
        .into_iter()
        .map(|c| CaseOption {
            id: c.id,
            title: c.text().title,
        })
        .collect();
    cases.sort_by_cached_key(|c| (c.title.to_lowercase(), c.id));
    Ok(cases)
}

async fn publication_options(firm_id: i64, case_id: i64) -> laravel::Result<Vec<PublicationOption>> {
    let publications = Publication::query()
        .filter(
            Publication::firm_id.eq(firm_id)
                & Publication::legal_case_id.eq(case_id)
                & Publication::source.ne("stf_manual"),
        )
        .order_by(Publication::availability_date.desc())
        .limit(50)
        .get()
        .await?;
    Ok(publications
        .into_iter()
        .map(|p| PublicationOption {
            id: p.id,
            availability_date: p.availability_date,
            tribunal: p.tribunal,
        })
        .collect())
}

async fn linked_deadline(firm_id: i64, deadline_id: Option<i64>) -> laravel::Result<Option<serde_json::Value>> {
    let Some(id) = deadline_id else {
        return Ok(None);
    };
    let deadline = Deadline::query()
        .filter(Deadline::id.eq(id) & Deadline::firm_id.eq(firm_id))
        .first()
        .await?;
    Ok(deadline.map(|d| {
        json!({
            "id": d.id,
            "title": d.title,
            "fatal_deadline": d.fatal_deadline,
            "cancelled": d.cancelled_at.is_some(),
        })
    }))
}

/// Why this user cannot open the communication now (pt-BR), or an empty list when they can (J3).
pub async fn open_blockers(
    user: &User,
    client: &DomicilioClient,
    communication: &DomicilioCommunication,
) -> laravel::Result<Vec<&'static str>> {
    let mut blockers = Vec::new();
    if !DomicilioPolicy::open(user, communication).await {
        blockers.push("Seu perfil não pode abrir comunicações do Domicílio.");
    }
    if communication.opened_at.is_some() {
        blockers.push("A comunicação já foi aberta.");
    }
    if communication.is_cancelled() {
        blockers.push("O tribunal cancelou a comunicação.");
    }
    if !client.checklist_complete() {
        blockers.push("A autorização da empresa (checklist) não está completa.");
    }
    if communication.legal_case_id.is_none() {
        blockers.push("Vincule a comunicação a um processo: o prazo é criado no momento da abertura.");
    }
    if communication.process_number().is_err() {
        blockers.push(UNREADABLE_PROCESS);
    }
    match DomicilioRepresentative::for_user(client.id, user.id).await? {
        Some(representative) => blockers.extend(representative.cpf_for_api().err()),
        None => blockers.push("Você não está cadastrado como representante desta empresa no Domicílio."),
    }
    match crate::models::DomicilioCredential::for_client(client.id).await? {
        Some(credential) => blockers.extend(credential.secret_for_api().err()),
        None => blockers.push("A empresa ainda não tem credenciais da API cadastradas."),
    }
    Ok(blockers)
}

#[laravel::input]
#[validate(authenticated)]
pub struct LinkInput {
    #[validate(required.message("Selecione o processo."))]
    pub legal_case_id: i64,
    /// The DJEN publication of the same act (optional, #103 F3).
    pub djen_publication_id: Option<i64>,
}

/// Links the communication to a case (and optionally to the DJEN publication of the same act). A communication whose
/// ciência was already taken gets its deadline right away.
async fn validate_link(
    user: &User,
    firm_id: i64,
    communication: &DomicilioCommunication,
    input: &LinkInput,
) -> laravel::Result<()> {
    if !LegalCase::can_view_id(user.id, firm_id, Some(input.legal_case_id)).await? {
        return Err(field_error("legal_case_id", "Selecione um processo do escritório."));
    }
    if communication.deadline_id.is_some() && communication.legal_case_id != Some(input.legal_case_id) {
        return Err(field_error(
            "legal_case_id",
            "A comunicação já gerou um prazo; o processo não pode mais ser trocado.",
        ));
    }
    let Some(publication_id) = input.djen_publication_id else {
        return Ok(());
    };
    let valid = Publication::query()
        .filter(
            Publication::id.eq(publication_id)
                & Publication::firm_id.eq(firm_id)
                & Publication::legal_case_id.eq(input.legal_case_id),
        )
        .exists()
        .await?;
    if valid {
        Ok(())
    } else {
        Err(field_error(
            "djen_publication_id",
            "Selecione uma publicação deste processo.",
        ))
    }
}

/// Applies a still-pending outcome now that the case is linked; returns the status message.
async fn apply_pending_outcome(
    firm_id: i64,
    communication: &DomicilioCommunication,
    user_id: i64,
) -> laravel::Result<&'static str> {
    if communication.outcome != OUTCOME_PENDING {
        return Ok("Comunicação vinculada ao processo.");
    }
    let client = DomicilioClient::find_for_firm(firm_id, communication.domicilio_client_id).await?;
    match outcomes::apply(&client, communication, Some(user_id)).await? {
        outcomes::Applied::DeadlineCreated(_) | outcomes::Applied::DeadlineUpdated(_) => {
            Ok("Comunicação vinculada; o prazo foi criado.")
        }
        outcomes::Applied::DeadlineKept(_) => Ok(
            "Comunicação vinculada. O prazo deste ato já existe e a data dele foi mantida: confira se ela está certa.",
        ),
        _ => Ok("Comunicação vinculada ao processo."),
    }
}

/// The link and what follows from it, all or nothing: a link without its deadline would look finished. The row is read
/// under its lock, because the listing job may settle it at the same time.
async fn link(user: &User, firm_id: i64, id: i64, input: &LinkInput) -> laravel::Result<&'static str> {
    db::transaction(async |_| {
        let mut communication = outcomes::locked(firm_id, id).await?;
        if !LegalCase::can_view_id(user.id, firm_id, communication.legal_case_id).await? {
            return Err(laravel::abort(404));
        }
        validate_link(user, firm_id, &communication, input).await?;
        update!(communication {
            legal_case_id: Some(input.legal_case_id),
            djen_publication_id: input.djen_publication_id,
        })
        .await?;
        record_activity(
            Some(firm_id),
            Some(user.id),
            "domicilio.linked",
            Some(SUBJECT_COMMUNICATION),
            Some(communication.id),
            json!({ "legal_case_id": input.legal_case_id, "djen_publication_id": input.djen_publication_id }),
        )
        .await?;
        apply_pending_outcome(firm_id, &communication, user.id).await
    })
    .await
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let communication = DomicilioCommunication::find_visible(user.id, ctx.firm.id, id).await?;
    user.authorize(DomicilioPolicy::work, &communication).await?;
    let input = request.validate::<LinkInput>().await?;
    let message = Box::pin(link(&user, ctx.firm.id, communication.id, &input)).await?;
    Ok(Redirect::to(communication_path(communication.id)).with("status", message))
}
