//! CRM: contacts, and interactions by proposal.

use laravel::db::FromRow;
use laravel::time::civil::{Date, Time};

use crate::http::handlers::agenda::TIMEZONE;
use crate::models::agent_runtime::{PROPOSAL_KIND_REGISTER_INTERACTION, SOURCE_CONTACT};
use crate::models::{Contact, ContactPolicy};
use crate::services::agent_runtime::clock::long_date_pt;
use crate::services::agent_runtime::proposals::RegisterInteractionProposalPayload;

use super::propose::{PreparedProposal, payload_json};
use super::*;

const SEARCH_LIMIT: i64 = 10;
const CONTACT_TYPES: &[&str] = &["lead", "client"];
/// The contact page's kinds of interaction, with the words the person who approves reads.
const CHANNELS: &[(&str, &str)] = &[
    ("ligacao", "ligação"),
    ("email", "e-mail"),
    ("reuniao", "reunião"),
    ("whatsapp", "WhatsApp"),
    ("nota", "nota"),
    ("agendamento", "agendamento"),
    ("documentos", "documentos"),
];
const DIRECTIONS: &[(&str, &str)] = &[
    ("entrada", "do contato para o escritório"),
    ("saida", "do escritório para o contato"),
    ("interna", "interna"),
];

pub(super) const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "buscar_contatos",
        title: "Procurando contatos",
        description: "Procura leads e clientes do CRM pelo nome. Devolve só ID, nome, tipo e situação, nunca \
                      documentos, telefones ou e-mails. Use para descobrir o contact_id de uma pessoa citada.",
        input_schema: search_schema,
        effect: ToolEffect::Read,
        permission: Some("crm.contacts.view"),
        module: "contatos",
        run: |ctx, args| Box::pin(search(ctx, args)),
    },
    ToolSpec {
        name: "propose_interaction",
        title: "Preparando uma interação para aprovação",
        description: "Propõe registrar no histórico de um contato uma interação que já aconteceu: ligação, e-mail, \
                      reunião, WhatsApp ou nota (requer aprovação humana). Não envia mensagens nem faz ligações.",
        input_schema: interaction_schema,
        effect: ToolEffect::Propose,
        permission: Some("crm.contacts.manage"),
        module: "contatos",
        run: |ctx, args| Box::pin(propose_interaction(ctx, args)),
    },
];

fn search_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": { "type": "string", "description": "Nome ou parte do nome do contato" },
            "type": {
                "type": "string",
                "enum": CONTACT_TYPES,
                "description": "lead (potencial cliente) ou client (cliente); opcional"
            },
            "limit": { "type": "integer", "description": "Máximo de resultados, de 1 a 10" }
        },
        "required": ["query"]
    })
}

/// All the assistant may know about a contact. Documents, phones and e-mails are not even read.
#[derive(FromRow)]
pub(super) struct ContactRow {
    pub(super) id: i64,
    pub(super) name: String,
    contact_type: String,
    status: String,
}

const CONTACT_COLUMNS: [&str; 4] = ["id", "name", "contact_type", "status"];

async fn search(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    require_contacts_view(ctx).await?;
    let name = required_arg(args, "query", "Informe em query o nome do contato.")?;
    let contact_type = choice_arg(args, "type", CONTACT_TYPES, "Tipo inválido. Use lead ou client.")?;
    // By name only. The contacts page also searches phones and e-mails, which the assistant is not to know.
    let contacts = db::table("contacts")
        .select(CONTACT_COLUMNS)
        .filter(Contact::firm_id.eq(ctx.firm_id) & Contact::anonymized_at.is_null())
        .filter(Contact::name.contains(&name))
        .filter(contact_type.map(|value| Contact::contact_type.eq(value)))
        .order_by(Contact::name.asc())
        .order_by(Contact::id.asc())
        .limit(limit_arg(args, SEARCH_LIMIT, SEARCH_LIMIT).unsigned_abs())
        .get::<ContactRow>()
        .await?;

    let items: Vec<Value> = contacts.iter().map(contact_entry).collect();
    Ok(ToolExecutionOutput {
        touched_sources: contacts.iter().map(|contact| contact_source(contact.id)).collect(),
        ..ToolExecutionOutput::cited(
            json!({ "found": items.len(), "contacts": items }),
            contacts
                .iter()
                .map(|contact| contact_citation(contact.id, &contact.name))
                .collect(),
        )
    })
}

async fn require_contacts_view(ctx: &ToolContext<'_>) -> Result<(), ToolStop> {
    if ContactPolicy::view_any(ctx.user, ctx.firm_id).await {
        return Ok(());
    }
    Err(denied_output("Permissão crm.contacts.view necessária para consultar contatos.").into())
}

/// Marks a call as holding a contact's data, so erasing the contact reaches it.
pub(super) fn contact_source(contact_id: i64) -> (String, i64, Option<i64>) {
    (SOURCE_CONTACT.to_string(), contact_id, None)
}

pub(super) fn contact_citation(id: i64, name: &str) -> ToolCitation {
    ToolCitation::internal(
        format!("contato:{id}"),
        "contato",
        id,
        format!("Contato #{id}: {name}"),
        format!("/erp/crm/contacts/{id}"),
    )
}

fn contact_entry(contact: &ContactRow) -> Value {
    json!({
        "source_ref": format!("contato:{}", contact.id),
        "id": contact.id,
        "name": contact.name,
        "type": contact.contact_type,
        "status": contact.status,
    })
}

/// The contact named by `contact_id`, if any. Missing and erased contacts look the same.
pub(super) async fn contact_arg(ctx: &ToolContext<'_>, args: &Value) -> Result<Option<ContactRow>, ToolStop> {
    let Some(contact_id) = int_arg(args, "contact_id") else {
        return Ok(None);
    };
    require_contacts_view(ctx).await?;
    let active = Contact::firm_id.eq(ctx.firm_id) & Contact::id.eq(contact_id) & Contact::anonymized_at.is_null();
    let contact = db::table("contacts")
        .select(CONTACT_COLUMNS)
        .filter(active)
        .first::<ContactRow>()
        .await?
        .ok_or_else(|| not_found_output("Contato não encontrado."))?;
    Ok(Some(contact))
}

fn interaction_schema() -> Value {
    let channels: Vec<&str> = CHANNELS.iter().map(|(value, _)| *value).collect();
    let directions: Vec<&str> = DIRECTIONS.iter().map(|(value, _)| *value).collect();
    json!({
        "type": "object",
        "properties": {
            "contact_id": { "type": "integer", "description": "ID do contato no CRM" },
            "channel": { "type": "string", "enum": channels, "description": "Como foi a interação" },
            "direction": {
                "type": "string",
                "enum": directions,
                "description": "entrada: o contato procurou o escritório; saida: o escritório procurou o contato; \
                                interna: anotação interna. Omita se a solicitação não disser."
            },
            "date": { "type": "string", "description": "Dia da interação (AAAA-MM-DD); omita se foi agora" },
            "time": { "type": "string", "description": "Horário da interação (HH:MM), se informado" },
            "summary": { "type": "string", "description": "Resumo fiel do que foi dito, até 2000 caracteres" }
        },
        "required": ["contact_id", "channel", "summary"]
    })
}

async fn propose_interaction(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    // The entry names no case, but a run about a sealed one proposes nothing at all.
    let run = propose::proposing_run(ctx, ctx.default_case_id).await?.run;
    let contact = contact_arg(ctx, args)
        .await?
        .ok_or_else(|| error_output("Informe contact_id para registrar uma interação."))?;
    let (channel, channel_label) = labelled_arg(args, "channel", CHANNELS)?
        .ok_or_else(|| error_output("Informe channel: o tipo da interação."))?;
    let (direction, direction_label) =
        labelled_arg(args, "direction", DIRECTIONS)?.unwrap_or(default_direction(channel));
    let (date, time) = occurred_at(&run, args)?;
    let payload = RegisterInteractionProposalPayload {
        contact_id: contact.id,
        contact_name: contact.name.clone(),
        channel: channel.to_string(),
        direction: direction.to_string(),
        occurred_at: format!("{date}T{}", time.strftime("%H:%M")),
        summary: plain_arg(args, "summary").ok_or_else(|| error_output("Informe em summary o resumo da interação."))?,
    };
    payload.check(ctx.user, ctx.firm_id).await.map_err(propose::refusal)?;

    let prepared = PreparedProposal {
        case_id: None,
        contact_id: Some(contact.id),
        kind: PROPOSAL_KIND_REGISTER_INTERACTION,
        summary: format!(
            "Registrar no histórico de {}: {channel_label} ({direction_label}), {} às {}",
            contact.name,
            long_date_pt(date),
            time.strftime("%H:%M"),
        ),
        payload_json: payload_json(&payload),
        title: format!("Interação com {}", contact.name),
        echo_case_id: false,
    };
    propose::record(ctx, &run, prepared).await
}

fn labelled_arg(
    args: &Value,
    key: &str,
    options: &'static [(&'static str, &'static str)],
) -> Result<Option<(&'static str, &'static str)>, ToolStop> {
    let values: Vec<&str> = options.iter().map(|(value, _)| *value).collect();
    let message = format!("{key} inválido. Use {}.", values.join(", "));
    let chosen = choice_arg(args, key, &values, &message)?;
    Ok(chosen.and_then(|chosen| options.iter().find(|(value, _)| *value == chosen).copied()))
}

/// Never `entrada`: an incoming entry tells the CRM that the contact replied, which stops their follow-ups, so it is
/// only recorded when the request says so.
fn default_direction(channel: &str) -> (&'static str, &'static str) {
    match channel {
        "nota" | "agendamento" | "documentos" => DIRECTIONS[2],
        _ => DIRECTIONS[1],
    }
}

/// When the interaction happened, São Paulo time. Without a date it was when the request was made: the same request
/// then always gives the same proposal. A date alone counts as noon of that day.
fn occurred_at(run: &AgentRun, args: &Value) -> Result<(Date, Time), ToolStop> {
    let asked_at = run.created_at.in_tz(TIMEZONE).map_err(laravel::Error::from)?;
    let date = date_arg(args, "date")?.unwrap_or(asked_at.date());
    let time = match time_arg(args, "time")? {
        Some(time) => time,
        None if date == asked_at.date() => asked_at.time(),
        None => Time::constant(12, 0, 0, 0),
    };
    Ok((date, time))
}
