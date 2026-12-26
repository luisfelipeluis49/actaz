//! Fail-closed eligibility, privacy, and historical-backfill checks (#220, ADR 0082).

use laravel::db::{self, FromRow};
use laravel::time::civil::Date;

use crate::models::case_act_explanation::{ACT_KINDS, SOURCE_PROCESS_MOVEMENT, SOURCE_PUBLICATION};
use crate::models::{Contact, LegalCase, Publication};
use crate::support::lenient_encrypted::LenientEncrypted;

use super::guard::{StructuredActFacts, infer_act_kind};

const UNREADABLE_MOVEMENT: &str =
    "O texto deste andamento está ilegível, e uma explicação não pode ser escrita. Fale com o suporte.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackfillDecision {
    Proceed,
    SkipInitialBackfill,
}

/// Automatic/batch hooks MUST call this before generating drafts or notifying clients on process monitoring syncs.
pub fn skip_if_initial_backfill(is_initial_backfill: bool) -> BackfillDecision {
    if is_initial_backfill {
        BackfillDecision::SkipInitialBackfill
    } else {
        BackfillDecision::Proceed
    }
}

pub struct EligibleCase {
    pub legal_case: LegalCase,
    pub contact: Contact,
}

/// Fail-closed check: case must exist in `firm_id`, be released to its client (`LegalCase::is_released_to_client`),
/// and have an active non-anonymized linked `Contact`.
pub async fn verify_case_eligibility(firm_id: i64, case_id: i64) -> laravel::Result<EligibleCase> {
    let legal_case = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    ensure_released_to_client(&legal_case)?;
    let contact_id = legal_case.contact_id.ok_or_else(|| {
        laravel::abort_with(
            422,
            "O processo precisa de um cliente ativo vinculado para gerar explicações.",
        )
    })?;
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id) & Contact::anonymized_at.is_null())
        .first()
        .await?
        .ok_or_else(|| {
            laravel::abort_with(
                422,
                "O cliente vinculado ao processo não está ativo ou foi anonimizado.",
            )
        })?;
    Ok(EligibleCase { legal_case, contact })
}

fn ensure_released_to_client(legal_case: &LegalCase) -> laravel::Result<()> {
    if !legal_case.can_be_released_to_client() {
        return Err(laravel::abort_with(
            422,
            "Explicações em linguagem simples não são permitidas em processos em segredo de justiça.",
        ));
    }
    if !legal_case.is_released_to_client() {
        return Err(laravel::abort_with(
            422,
            "Ative o Portal do Cliente neste processo antes de gerar explicações para o cliente.",
        ));
    }
    Ok(())
}

pub struct LoadedSourceAct {
    pub act_date: Option<Date>,
    pub facts: StructuredActFacts,
}

#[derive(FromRow)]
struct MovementSourceRow {
    occurred_date: Date,
    description_encrypted: LenientEncrypted<String>,
    tribunal: String,
}

/// Loads structured facts for a publication or process movement belonging to `(firm_id, legal_case.id)`.
pub async fn load_source_facts(
    firm_id: i64,
    legal_case: &LegalCase,
    source_kind: &str,
    source_id: i64,
    requested_act_kind: Option<&str>,
) -> laravel::Result<LoadedSourceAct> {
    match source_kind {
        SOURCE_PUBLICATION => load_publication_facts(firm_id, legal_case, source_id, requested_act_kind).await,
        SOURCE_PROCESS_MOVEMENT => load_movement_facts(firm_id, legal_case, source_id, requested_act_kind).await,
        _ => Err(laravel::abort_with(422, "Origem do ato processual inválida.")),
    }
}

fn resolve_act_kind(requested: Option<&str>, source_kind: &str, text: &str) -> laravel::Result<String> {
    match requested.map(str::trim).filter(|s| !s.is_empty()) {
        Some(kind) if ACT_KINDS.contains(&kind) => Ok(kind.to_string()),
        Some(_) => Err(laravel::abort_with(422, "Tipo de ato processual inválido.")),
        None => Ok(infer_act_kind(source_kind, text).to_string()),
    }
}

async fn load_publication_facts(
    firm_id: i64,
    legal_case: &LegalCase,
    publication_id: i64,
    requested_act_kind: Option<&str>,
) -> laravel::Result<LoadedSourceAct> {
    let pub_row = Publication::query()
        .filter(
            Publication::firm_id.eq(firm_id)
                & Publication::id.eq(publication_id)
                & Publication::legal_case_id.eq(Some(legal_case.id)),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let excerpt: String = pub_row.raw_text.chars().take(1500).collect();
    let act_kind = resolve_act_kind(requested_act_kind, SOURCE_PUBLICATION, &excerpt)?;
    let act_date = pub_row.publication_date.unwrap_or(pub_row.availability_date);
    let mut extra = vec![pub_row.availability_date.to_string()];
    if let Some(pub_date) = pub_row.publication_date {
        extra.push(pub_date.to_string());
    }
    let facts = StructuredActFacts {
        act_kind,
        act_date: Some(act_date.to_string()),
        case_number: legal_case.case_number.clone().or(pub_row.case_number),
        court: legal_case.court.clone().or(Some(pub_row.tribunal)),
        summary_excerpt: excerpt,
        extra_allowed_facts: extra,
    };
    Ok(LoadedSourceAct {
        act_date: Some(act_date),
        facts,
    })
}

fn movement_excerpt(movement_id: i64, row: &MovementSourceRow) -> laravel::Result<String> {
    let description = row
        .description_encrypted
        .read("process_movements", movement_id)
        .map_err(|_| laravel::abort_with(422, UNREADABLE_MOVEMENT))?;
    let description = description.map(String::as_str).unwrap_or_default();
    Ok(description.chars().take(1500).collect())
}

async fn load_movement_facts(
    firm_id: i64,
    legal_case: &LegalCase,
    movement_id: i64,
    requested_act_kind: Option<&str>,
) -> laravel::Result<LoadedSourceAct> {
    let case_id = legal_case.id;
    let row = db::query!(
        "SELECT (m.occurred_at AT TIME ZONE 'America/Sao_Paulo')::date AS occurred_date,
                m.description_encrypted, mon.tribunal
         FROM process_movements m
         JOIN process_monitors mon ON mon.firm_id = m.firm_id AND mon.id = m.monitor_id
         WHERE m.firm_id = {firm_id} AND m.id = {movement_id} AND mon.legal_case_id = {case_id}"
    )
    .select_one_as::<MovementSourceRow>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let excerpt = movement_excerpt(movement_id, &row)?;
    let act_kind = resolve_act_kind(requested_act_kind, SOURCE_PROCESS_MOVEMENT, &excerpt)?;
    let facts = StructuredActFacts {
        act_kind,
        act_date: Some(row.occurred_date.to_string()),
        case_number: legal_case.case_number.clone(),
        court: legal_case.court.clone().or(Some(row.tribunal)),
        summary_excerpt: excerpt,
        extra_allowed_facts: Vec::new(),
    };
    Ok(LoadedSourceAct {
        act_date: Some(row.occurred_date),
        facts,
    })
}
