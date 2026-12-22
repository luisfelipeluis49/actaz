//! Agenda: the user's own calendar, and tasks and appointments by proposal.

use std::collections::HashMap;

use laravel::time::ToSpan;
use laravel::time::civil::{Date, Time};

use crate::http::handlers::agenda::AgendaScope;
use crate::http::handlers::agenda::items::{self, AgendaItem};
use crate::models::TaskPolicy;
use crate::models::agent_runtime::{PROPOSAL_KIND_CREATE_APPOINTMENT, PROPOSAL_KIND_CREATE_TASK};
use crate::models::task::AGENDA_AREAS;
use crate::services::agent_runtime::case_context::visible_case_titles;
use crate::services::agent_runtime::clock::{long_date_pt, weekday_pt};
use crate::services::agent_runtime::proposals::{CreateAppointmentProposalPayload, CreateTaskProposalPayload};

use super::propose::{PreparedProposal, Proposing, payload_json, title_arg};
use super::*;

const DEFAULT_DAYS: i64 = 7;
const MAX_DAYS: i64 = 31;
const MAX_LISTED: usize = 60;

pub(super) const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "listar_agenda",
        title: "Consultando a agenda",
        description: "Lista a agenda do próprio usuário em um período: compromissos, tarefas, audiências, perícias e \
                      prazos sob sua responsabilidade. Em prazos, deadline_date diz se o dia é o da data interna \
                      (soft) ou o da data fatal (fatal).",
        input_schema: agenda_schema,
        effect: ToolEffect::Read,
        permission: Some("agenda.view"),
        module: "agenda",
        run: |ctx, args| Box::pin(user_agenda(ctx, args)),
    },
    ToolSpec {
        name: "propose_case_task",
        title: "Preparando uma tarefa para aprovação",
        description: "Propõe a criação de uma tarefa/lembrete vinculada a um processo ou, sem legal_case_id, avulsa \
                      (requer aprovação humana).",
        input_schema: task_schema,
        effect: ToolEffect::Propose,
        permission: Some("agenda.manage"),
        module: "agenda",
        run: |ctx, args| Box::pin(propose_task(ctx, args)),
    },
    ToolSpec {
        name: "propose_appointment",
        title: "Preparando um compromisso para aprovação",
        description: "Propõe marcar um compromisso na agenda do usuário: reunião, atendimento ou outro evento com dia \
                      e horário (requer aprovação humana). Não use para prazos processuais nem para audiências.",
        input_schema: appointment_schema,
        effect: ToolEffect::Propose,
        permission: Some("agenda.manage"),
        module: "agenda",
        run: |ctx, args| Box::pin(propose_appointment(ctx, args)),
    },
];

fn agenda_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "from": { "type": "string", "description": "Primeiro dia (AAAA-MM-DD); padrão: hoje" },
            "to": { "type": "string", "description": "Último dia (AAAA-MM-DD); padrão: 7 dias depois, no máximo 31" }
        }
    })
}

async fn user_agenda(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    if !TaskPolicy::view_any(ctx.user, ctx.firm_id).await {
        return Err(denied_output("Permissão agenda.view necessária para consultar a agenda.").into());
    }
    let (from, to) = period_arg(args, DEFAULT_DAYS, MAX_DAYS)?;
    let titles = visible_case_titles(ctx.user, ctx.firm_id, None).await?;
    let scope = AgendaScope {
        assignee_id: Some(ctx.user.id),
        ..agenda_scope(ctx, &titles).await
    };
    let items = Box::pin(items::collect(&scope, from, to)).await?;
    Ok(agenda_output(items, &titles, (from, to), "Agenda", ctx.unsealed_only))
}

/// Everything the agenda module may show the user, over the cases in `titles`. A sealed case is in it without its
/// title: the module skips the hearings of a case it does not know, and they are to be counted.
pub(super) async fn agenda_scope(ctx: &ToolContext<'_>, titles: &HashMap<i64, Option<String>>) -> AgendaScope {
    let case_titles = titles
        .iter()
        .filter_map(|(id, title)| match title {
            Some(title) => Some((*id, title.clone())),
            None if ctx.unsealed_only => None,
            None => Some((*id, SEALED_PLACEHOLDER.to_string())),
        })
        .collect();
    AgendaScope {
        firm_id: ctx.firm_id,
        user_id: ctx.user.id,
        area: None,
        assignee_id: None,
        legal_case_id: None,
        can_view_cases: can_view_cases(ctx.user, ctx.firm_id).await,
        member_names: HashMap::new(),
        case_titles,
    }
}

/// Items of sealed cases are only counted: neither their title nor their time reaches the model. `page` is where the
/// user sees them.
pub(super) fn agenda_output(
    items: Vec<AgendaItem>,
    titles: &HashMap<i64, Option<String>>,
    (from, to): (Date, Date),
    page: &str,
    unsealed_only: bool,
) -> ToolExecutionOutput {
    let found = items.len();
    let open: Vec<AgendaItem> = items.into_iter().filter(|item| on_open_case(item, titles)).collect();
    let total = open.len();
    let restricted = if unsealed_only { 0 } else { found - total };
    let mut output = ToolExecutionOutput::bare("ok", Value::Null);
    let mut listed = Vec::new();
    for item in open.iter().take(MAX_LISTED) {
        output.touched_case_ids.extend(item.legal_case_id());
        let (citation, entry) = agenda_entry(item);
        output.citations.push(citation);
        listed.push(entry);
    }
    cases::append_case_citations(
        &mut output.citations,
        open.iter().take(MAX_LISTED).filter_map(AgendaItem::legal_case_id),
        titles,
    );
    output.result = json!({
        "from": from.to_string(),
        "to": to.to_string(),
        "total": total,
        "truncated": total > listed.len(),
        "items": listed,
        "restricted_count": restricted,
        "note": format!(
            "Itens de processos restritos não são detalhados aqui (restricted_count); veja a página {page}."
        ),
    });
    output
}

fn on_open_case(item: &AgendaItem, titles: &HashMap<i64, Option<String>>) -> bool {
    match item.legal_case_id() {
        Some(case_id) => titles.get(&case_id).is_some_and(Option::is_some),
        None => true,
    }
}

/// What the model gets of an item besides its source and weekday, by the agenda page's own names. Notes and meeting
/// links stay out: they may hold anything a person typed.
const SHOWN_FIELDS: [&str; 17] = [
    "id",
    "title",
    "date",
    "end_date",
    "start_time",
    "end_time",
    "time",
    "all_day",
    "location",
    "place",
    "mode",
    "status",
    "priority",
    "deadline_date",
    "examination_event",
    "legal_case_id",
    "case_title",
];

fn agenda_entry(item: &AgendaItem) -> (ToolCitation, Value) {
    let (kind, id, date, title, href) = identity(item);
    let source = format!("{kind}:{id}");
    let page_item = json!(item);
    let mut entry = json!({ "source_ref": source, "type": kind, "weekday": weekday_pt(date) });
    for field in SHOWN_FIELDS {
        if let Some(value) = page_item.get(field).filter(|value| !value.is_null()) {
            entry[field] = value.clone();
        }
    }
    let label = format!("{title} ({})", long_date_pt(date));
    (ToolCitation::internal(source, kind, id, label, href), entry)
}

/// The citation kind, id, day, title and page of an item.
fn identity(item: &AgendaItem) -> (&'static str, i64, Date, &str, String) {
    let court_events = "/erp/juridico/audiencias-pericias".to_string();
    match item {
        AgendaItem::Appointment(item) => ("compromisso", item.id, item.date, &item.title, agenda_href(&item.area)),
        AgendaItem::Task(item) => ("tarefa", item.id, item.date, &item.title, agenda_href(&item.area)),
        AgendaItem::Hearing(item) => ("audiencia", item.id, item.date, &item.title, court_events),
        AgendaItem::ExpertExamination(item) => ("pericia", item.id, item.date, &item.title, court_events),
        AgendaItem::Deadline(item) => {
            let page = format!("/erp/juridico/prazos/{}", item.id);
            ("prazo", item.id, item.date, &item.title, page)
        }
    }
}

fn agenda_href(area: &str) -> String {
    match area {
        "crm" => "/erp/crm/agenda",
        "adm" => "/erp/adm/agenda",
        _ => "/erp/juridico/agenda",
    }
    .to_string()
}

fn task_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "legal_case_id": { "type": "integer", "description": "ID do processo no ERP; omita em tarefa avulsa" },
            "title": { "type": "string", "description": "Título da tarefa (até 255 caracteres)" },
            "description": { "type": "string", "description": "Descrição opcional da tarefa" },
            "priority": { "type": "string", "enum": ["low", "normal", "high"] },
            "due_on": { "type": "string", "description": "Data prevista opcional (YYYY-MM-DD)" },
            "area": area_schema()
        },
        "required": ["title"]
    })
}

fn area_schema() -> Value {
    json!({
        "type": "string",
        "enum": AGENDA_AREAS,
        "description": "Agenda em que aparece: law (Jurídico), crm (CRM) ou adm (Administrativo); opcional"
    })
}

/// The agenda an item shows up in: the one asked for, else CRM for something about a contact only, else Jurídico.
fn area_arg(args: &Value, about_contact_only: bool) -> Result<String, ToolStop> {
    let default = if about_contact_only { "crm" } else { "law" };
    let chosen = choice_arg(args, "area", &AGENDA_AREAS, "Área inválida. Use law, crm ou adm.")?;
    Ok(chosen.unwrap_or_else(|| default.to_string()))
}

fn required_title(args: &Value) -> Result<String, ToolStop> {
    title_arg(args).ok_or_else(|| error_output("Informe um título válido (até 255 caracteres).").into())
}

async fn propose_task(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    let case_id = ctx.case_id(args);
    let run = propose::proposing_run(ctx, case_id).await?.run;
    // Without a case nothing above asked for a permission yet. About a case, only the approval asks for this one.
    if case_id.is_none() && !TaskPolicy::create(ctx.user, ctx.firm_id).await {
        return Err(denied_output("Permissão agenda.manage necessária para criar tarefas.").into());
    }
    let title = required_title(args)?;
    let due_on = date_arg(args, "due_on")?;
    let priority = match str_arg(args, "priority").as_deref() {
        Some("low") => "low",
        Some("high") => "high",
        _ => "normal",
    };
    let payload = CreateTaskProposalPayload {
        legal_case_id: case_id,
        title: title.clone(),
        description: plain_arg(args, "description"),
        priority: priority.to_string(),
        due_on: due_on.map(|date| date.to_string()),
        area: Some(area_arg(args, false)?),
    };
    let due = due_on.map(|date| format!(" (para {})", long_date_pt(date)));
    let prepared = PreparedProposal {
        case_id,
        contact_id: None,
        kind: PROPOSAL_KIND_CREATE_TASK,
        summary: format!("Criar tarefa: {title}{}", due.unwrap_or_default()),
        payload_json: payload_json(&payload),
        title,
        echo_case_id: case_id.is_some(),
    };
    propose::record(ctx, &run, prepared).await
}

fn appointment_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": { "type": "string", "description": "Título do compromisso (até 255 caracteres)" },
            "date": { "type": "string", "description": "Dia (AAAA-MM-DD)" },
            "start_time": { "type": "string", "description": "Horário de início (HH:MM)" },
            "end_time": { "type": "string", "description": "Horário de término (HH:MM); padrão: uma hora depois" },
            "location": { "type": "string", "description": "Local, se informado" },
            "description": { "type": "string", "description": "Observações, se houver" },
            "legal_case_id": { "type": "integer", "description": "ID do processo relacionado, se houver" },
            "contact_id": { "type": "integer", "description": "ID do contato relacionado, se houver" },
            "area": area_schema()
        },
        "required": ["title", "date", "start_time"]
    })
}

async fn propose_appointment(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    let case_id = ctx.case_id(args);
    let Proposing { run, case } = propose::proposing_run(ctx, case_id).await?;
    let contact = crm::contact_arg(ctx, args).await?;
    let title = required_title(args)?;
    let (date, start, end) = appointment_time(args)?;
    let payload = CreateAppointmentProposalPayload {
        title: title.clone(),
        area: area_arg(args, case_id.is_none() && contact.is_some())?,
        date: date.to_string(),
        start_time: start,
        end_time: end,
        location: plain_arg(args, "location"),
        description: plain_arg(args, "description"),
        legal_case_id: case_id,
        contact_id: contact.as_ref().map(|contact| contact.id),
        contact_name: contact.map(|contact| contact.name),
    };
    let checked = payload.checked_form(ctx.user, ctx.firm_id).await;
    checked.map_err(propose::refusal)?;

    let prepared = PreparedProposal {
        case_id,
        contact_id: payload.contact_id,
        kind: PROPOSAL_KIND_CREATE_APPOINTMENT,
        summary: format!(
            "Agendar compromisso: {title} ({}, das {} às {}){}",
            long_date_pt(date),
            payload.start_time,
            payload.end_time,
            propose::about(payload.contact_name.as_deref(), case.as_deref()),
        ),
        payload_json: payload_json(&payload),
        title,
        echo_case_id: case_id.is_some(),
    };
    propose::record(ctx, &run, prepared).await
}

/// The day and the two `HH:MM` times. Without an end it lasts one hour, which the person sees before approving.
fn appointment_time(args: &Value) -> Result<(Date, String, String), ToolStop> {
    let missing = || error_output("Informe date (AAAA-MM-DD) e start_time (HH:MM) do compromisso.");
    let date = date_arg(args, "date")?.ok_or_else(missing)?;
    let start = time_arg(args, "start_time")?.ok_or_else(missing)?;
    let end = match time_arg(args, "end_time")? {
        Some(end) => end,
        None => start.saturating_add(1.hour()),
    };
    let text = |time: Time| time.strftime("%H:%M").to_string();
    Ok((date, text(start), text(end)))
}
