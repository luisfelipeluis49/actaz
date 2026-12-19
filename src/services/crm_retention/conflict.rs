use laravel::crypt::{self, Encrypted};
use laravel::db::{self, query};
use laravel::time::civil::Date;
use serde_json::json;

use crate::models::record_activity;
use crate::services::crm_conflicts;
use crate::support::civil_periods::add_years_cc132;

use super::Basis;

#[derive(db::FromRow)]
struct Party {
    name: String,
    name_key: String,
    document: Option<Encrypted<String>>,
}

struct ConflictRecordInput<'a> {
    firm_id: i64,
    name: &'a str,
    document: Option<&'a str>,
    triage_date: Date,
    erased_on: Date,
    purge_on: Option<Date>,
    kind: &'a str,
    parties: &'a [Party],
    engagement_years: Option<(i32, i32)>,
}

pub(super) async fn keep_conflict(firm_id: i64, contact_id: i64, today: Date) -> laravel::Result<bool> {
    let parties = load_opposing_parties(firm_id, contact_id).await?;
    if parties.is_empty() && !has_issued_proposal(firm_id, contact_id).await? {
        return Ok(false);
    }
    let (name, triage_date, document) = query!(
        "SELECT c.name, COALESCE((c.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date, {today}),
                (SELECT min(d.cnpj) FROM domicilio_clients d WHERE d.firm_id = c.firm_id AND d.contact_id = c.id)
         FROM contacts c WHERE c.firm_id = {firm_id} AND c.id = {contact_id}"
    )
    .select_one_as::<(String, Date, Option<String>)>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let purge_on = add_years_cc132(today, 5);
    save_conflict_record(ConflictRecordInput {
        firm_id,
        name: &name,
        document: document.as_deref(),
        triage_date,
        erased_on: today,
        purge_on: Some(purge_on),
        kind: "ex_lead",
        parties: &parties,
        engagement_years: None,
    })
    .await?;
    Ok(true)
}

async fn load_opposing_parties(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<Party>> {
    query!(
        "SELECT p.name, p.name_key, p.document FROM opportunity_opposing_parties p
         JOIN opportunities o ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
         WHERE o.firm_id = {firm_id} AND o.contact_id = {contact_id} ORDER BY p.id"
    )
    .select_as::<Party>()
    .await
}

async fn has_issued_proposal(firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
    Ok(query!(
        "SELECT EXISTS (SELECT 1 FROM proposals p JOIN opportunities o
         ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
         WHERE o.firm_id = {firm_id} AND o.contact_id = {contact_id} AND p.issuance IS NOT NULL)"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false))
}

pub(super) async fn keep_client_conflict(firm_id: i64, contact_id: i64, today: Date) -> laravel::Result<bool> {
    if !has_conflict_material(firm_id, contact_id).await? {
        return Ok(false);
    }
    let (name, triage_date, document, start_year, end_year) = load_engagement(firm_id, contact_id, today).await?;
    let mut parties = load_opposing_parties(firm_id, contact_id).await?;
    let case_parties = query!(
        "SELECT opposing_party FROM legal_cases
         WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND NOT is_sealed
           AND opposing_party IS NOT NULL ORDER BY id"
    )
    .select_as::<(String,)>()
    .await?;
    for (name,) in case_parties {
        if !name.trim().is_empty() {
            parties.push(Party {
                name_key: crm_conflicts::normalize_name(&name),
                name,
                document: None,
            });
        }
    }
    save_conflict_record(ConflictRecordInput {
        firm_id,
        name: &name,
        document: document.as_deref(),
        triage_date,
        erased_on: today,
        purge_on: None,
        kind: "ex_cliente",
        parties: &parties,
        engagement_years: Some((start_year, end_year)),
    })
    .await?;
    Ok(true)
}

async fn has_conflict_material(firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
    let has_opposing_party = query!(
        "SELECT EXISTS (
             SELECT 1 FROM opportunity_opposing_parties p
             JOIN opportunities o ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
             WHERE o.firm_id = {firm_id} AND o.contact_id = {contact_id}
         )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    let has_linked_case =
        query!("SELECT EXISTS (SELECT 1 FROM legal_cases WHERE firm_id = {firm_id} AND contact_id = {contact_id})")
            .scalar::<bool>()
            .await?;
    Ok(has_opposing_party || has_linked_case.unwrap_or(false))
}

async fn load_engagement(
    firm_id: i64,
    contact_id: i64,
    today: Date,
) -> laravel::Result<(String, Date, Option<String>, i32, i32)> {
    query!(
        "SELECT c.name,
                (c.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date,
                (SELECT min(d.cnpj) FROM domicilio_clients d WHERE d.firm_id = c.firm_id AND d.contact_id = c.id),
                LEAST(
                    COALESCE((SELECT min(EXTRACT(YEAR FROM l.opened_on)::int)
                              FROM legal_cases l WHERE l.firm_id = c.firm_id AND l.contact_id = c.id), e.end_year),
                    COALESCE((SELECT min(EXTRACT(YEAR FROM l.created_at AT TIME ZONE 'America/Sao_Paulo')::int)
                              FROM legal_cases l WHERE l.firm_id = c.firm_id AND l.contact_id = c.id), e.end_year),
                    COALESCE((SELECT min(EXTRACT(YEAR FROM o.won_at AT TIME ZONE 'America/Sao_Paulo')::int)
                              FROM opportunities o WHERE o.firm_id = c.firm_id AND o.contact_id = c.id), e.end_year),
                    COALESCE((SELECT min(EXTRACT(YEAR FROM o.created_at AT TIME ZONE 'America/Sao_Paulo')::int)
                              FROM opportunities o WHERE o.firm_id = c.firm_id AND o.contact_id = c.id), e.end_year),
                    EXTRACT(YEAR FROM c.created_at AT TIME ZONE 'America/Sao_Paulo')::int,
                    e.end_year
                ),
                e.end_year
         FROM contacts c
         CROSS JOIN LATERAL (
             SELECT COALESCE(
                 EXTRACT(YEAR FROM (SELECT max(l.closed_on) FROM legal_cases l
                     WHERE l.firm_id = c.firm_id AND l.contact_id = c.id))::int,
                 EXTRACT(YEAR FROM {today})::int
             ) AS end_year
         ) e
         WHERE c.firm_id = {firm_id} AND c.id = {contact_id}"
    )
    .select_one_as::<(String, Date, Option<String>, i32, i32)>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

async fn save_conflict_record(input: ConflictRecordInput<'_>) -> laravel::Result<()> {
    let ConflictRecordInput {
        firm_id,
        name,
        document,
        triage_date,
        erased_on,
        purge_on,
        kind,
        parties,
        engagement_years,
    } = input;
    let subject_name = crypt::encrypt_string(name)?;
    let (subject_document, subject_document_index) = protect_document(firm_id, document)?;
    let opposing_parties = parties
        .iter()
        .map(|party| {
            let (document, document_index) = protect_document(firm_id, party.document.as_deref().map(String::as_str))?;
            Ok(json!({"name_key": party.name_key, "document": document, "document_index": document_index}))
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    let opposing_parties = json!(opposing_parties);
    let names =
        serde_json::to_string(&parties.iter().map(|p| &p.name).collect::<Vec<_>>()).expect("strings serialize as JSON");
    let opposing_party_names = crypt::encrypt_string(&names)?;
    let (engagement_start_year, engagement_end_year) = engagement_years.unzip();
    query!(
        "INSERT INTO crm_conflict_records
         (firm_id, subject_name, subject_document, subject_document_index, opposing_parties, opposing_party_names,
          triage_date, erased_on, purge_on, kind, engagement_start_year, engagement_end_year)
         VALUES ({firm_id}, {subject_name}, {subject_document}, {subject_document_index}, {opposing_parties}, {opposing_party_names},
                 {triage_date}, {erased_on}, {purge_on}, {kind}, {engagement_start_year}, {engagement_end_year})"
    ).insert().await?;
    Ok(())
}

fn protect_document(firm_id: i64, document: Option<&str>) -> laravel::Result<(Option<String>, Option<String>)> {
    let Some(document) = document else {
        return Ok((None, None));
    };
    Ok((
        Some(crypt::encrypt_string(document)?),
        Some(crm_conflicts::document_index(firm_id, document)?),
    ))
}

#[derive(db::FromRow)]
pub struct ConflictRecord {
    pub id: i64,
    pub kind: String,
    pub subject_name: Encrypted<String>,
    pub opposing_party_names: Encrypted<String>,
    pub triage_date: Date,
    pub erased_on: Date,
}

pub(super) async fn audit(
    firm_id: i64,
    contact_id: i64,
    actor_id: Option<i64>,
    action: &str,
    basis: Basis,
    kept: bool,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        actor_id,
        action,
        Some("contact"),
        Some(contact_id),
        json!({"basis": basis.label(), "conflict_record_kept": kept}),
    )
    .await?;
    Ok(())
}
