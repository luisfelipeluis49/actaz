//! Proposal terms, issuance, versioning and lifecycle for CRM rules 6 and 10–14.
use laravel::db::query;
use laravel::time::{ToSpan, civil::Date};
use laravel::{crypt, now};
use serde::de::DeserializeOwned;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::models::Firm;
use crate::models::opportunity::Opportunity;
use crate::models::proposal::{Proposal, ProposalEventKind};
use crate::models::seccional_fee_minimum::SeccionalFeeMinimum;
use crate::services::crm_funnel::field_error;
use crate::services::follow_ups::{on_or_after_business_day, sao_paulo_date};
use crate::support::fees::{Assessment, assess};
use crate::support::lenient_encrypted::report_unreadable;

pub const DEFAULT_VALIDITY: u16 = 15;
const MAX_VALIDITY: u16 = 3650;
const REQUIRED_TERMS: &str = "CED, art. 48, § 1º; EOAB, arts. 22–24-A";

mod lifecycle;
mod terms;

use lifecycle::log;
pub use lifecycle::{expire, issue, resolve};
pub use terms::{Parties, ProposalTerms, Review, Scope};

pub fn today() -> laravel::Result<Date> {
    sao_paulo_date(now().timestamp())
}

pub fn valid_until(sent_on: Date, days: u16) -> laravel::Result<Date> {
    if !(1..=MAX_VALIDITY).contains(&days) {
        return Err(field_error("validity_days", "Informe a validade entre 1 e 3.650 dias."));
    }
    let end = sent_on.checked_add(i64::from(days).days())?;
    Ok(on_or_after_business_day(end))
}

/// The terms of a proposal or template. An offer to a client is never shown, sent or copied with a part missing, so
/// terms that no key opens are refused as a whole (#519).
pub fn opened<T: DeserializeOwned>(table: &'static str, id: i64, stored: &str) -> laravel::Result<T> {
    crypt::decrypt(stored).map_err(|_| {
        report_unreadable(table, id);
        laravel::abort_with(
            422,
            "Os termos guardados estão ilegíveis. Fale com o suporte ou crie outra proposta.",
        )
    })
}

pub async fn find(firm_id: i64, opportunity_id: i64, id: i64) -> laravel::Result<Proposal> {
    Proposal::query()
        .filter(Proposal::firm_id.eq(firm_id) & Proposal::opportunity_id.eq(opportunity_id) & Proposal::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

pub async fn lock_opportunity(firm_id: i64, id: i64) -> laravel::Result<()> {
    query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND id = {id} FOR NO KEY UPDATE")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

pub async fn default_uf(firm_id: i64) -> laravel::Result<Option<String>> {
    Ok(query!("SELECT proposal_default_uf FROM firms WHERE id = {firm_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten())
}

pub async fn find_minimum(firm_id: i64, id: i64) -> laravel::Result<SeccionalFeeMinimum> {
    SeccionalFeeMinimum::query()
        .filter(SeccionalFeeMinimum::firm_id.eq(firm_id) & SeccionalFeeMinimum::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

pub async fn matching_minimum(
    firm_id: i64,
    opportunity: &Opportunity,
    terms: &ProposalTerms,
    service_uf: Option<&str>,
) -> laravel::Result<Option<SeccionalFeeMinimum>> {
    let Some(id) = terms.minimum_id else { return Ok(None) };
    let minimum = SeccionalFeeMinimum::query()
        .filter(SeccionalFeeMinimum::firm_id.eq(firm_id) & SeccionalFeeMinimum::id.eq(id))
        .first()
        .await?;
    Ok(minimum.filter(|minimum| {
        Some(minimum.uf.as_str()) == service_uf
            && minimum
                .practice_area
                .as_deref()
                .is_none_or(|area| area == opportunity.practice_area)
    }))
}

pub async fn calculate(
    firm_id: i64,
    opportunity: &Opportunity,
    terms: &ProposalTerms,
) -> laravel::Result<(Assessment, Option<SeccionalFeeMinimum>, Option<String>)> {
    let service_uf = match &terms.service_uf {
        Some(uf) => Some(uf.clone()),
        None => default_uf(firm_id).await?,
    };
    let minimum = matching_minimum(firm_id, opportunity, terms, service_uf.as_deref()).await?;
    let mut assessment = assess(
        &terms.fee,
        &opportunity.practice_area,
        minimum.as_ref().map(|row| row.minimum_cents),
    );
    if terms.minimum_id.is_some() && minimum.is_none() {
        assessment.block(
            "minimum_invalid",
            "Selecione um serviço disponível para a UF e a área de atuação.",
            "CED, art. 48, § 6º; EOAB, art. 58, V",
        );
    } else if minimum.is_none() && !terms.fee.pro_bono {
        assessment.warn(
            "minimum_unverified",
            "A proposta está sem referência de mínimo seccional. Confirme que verificou a tabela aplicável.",
            "CED, art. 48, § 6º; EOAB, art. 58, V",
        );
    }
    Ok((assessment, minimum, service_uf))
}

pub async fn review(
    firm: &Firm,
    opportunity: &Opportunity,
    author: i64,
    terms: &ProposalTerms,
) -> laravel::Result<Review> {
    let (mut assessment, minimum, service_uf) = calculate(firm.id, opportunity, terms).await?;
    let mut parties = load_parties(firm.id, opportunity, author, service_uf.as_deref()).await?;
    apply_site_identity(&mut parties, firm, service_uf.as_deref());
    terms.check_required(&parties, &mut assessment);
    Ok(Review {
        parties,
        assessment,
        minimum,
        service_uf,
    })
}

async fn load_parties(
    firm_id: i64,
    opportunity: &Opportunity,
    author: i64,
    service_uf: Option<&str>,
) -> laravel::Result<Parties> {
    let contact_id = opportunity.contact_id;
    // A won or lost opportunity may still name somebody who has left. The author signs then, as without a person.
    let member_id = opportunity.responsible_member_id;
    query!(
        "SELECT contact.name AS client, firm.name AS firm, lawyer.name AS lawyer, registration.oab
         FROM contacts AS contact JOIN firms AS firm ON firm.id = contact.firm_id
         LEFT JOIN LATERAL (
             SELECT member.user_id, users.name FROM firm_user AS member
             JOIN profiles ON profiles.id = member.profile_id
             JOIN users ON users.id = member.user_id
             WHERE member.firm_id = {firm_id} AND member.active
                AND profiles.name IN ('Administrator', 'AutonomousLawyer')
                AND CASE WHEN EXISTS (
                    SELECT 1 FROM firm_user AS chosen JOIN profiles AS kind ON kind.id = chosen.profile_id
                    WHERE chosen.firm_id = {firm_id} AND chosen.id = {member_id} AND chosen.active
                       AND kind.name IN ('Administrator', 'AutonomousLawyer')
                ) THEN member.id = {member_id} ELSE member.user_id = {author} END
         ) AS lawyer ON true
         LEFT JOIN LATERAL (
            SELECT 'OAB/' || state || ' ' || number AS oab FROM member_oab_registrations
             WHERE firm_id = {firm_id} AND user_id = lawyer.user_id AND active
             ORDER BY (state = {service_uf}) DESC NULLS LAST, (kind = 'principal') DESC, id LIMIT 1
         ) AS registration ON true
         WHERE contact.firm_id = {firm_id} AND contact.id = {contact_id}"
    )
    .select_as::<Parties>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))
}

/// The published site identity overrides the lawyer and the OAB registration of the proposal.
fn apply_site_identity(parties: &mut Parties, firm: &Firm, service_uf: Option<&str>) {
    if let Some(identity) = firm.published_site_identity()
        && let Some(registration) = identity
            .registrations
            .iter()
            .find(|registration| Some(registration.state.as_str()) == service_uf)
            .or_else(|| identity.registrations.first())
    {
        parties.lawyer = identity.responsible_name.clone();
        parties.oab = Some(format!("OAB/{} {}", registration.state, registration.number));
    }
}

pub fn review_digest(proposal: &Proposal, opportunity: &Opportunity, review: &Review) -> String {
    let mut digest = Sha256::new();
    // The ciphertext changes with every draft save, including saves whose price stays the same.
    digest.update(&proposal.terms);
    digest.update(json!([proposal.id, opportunity.practice_area, review]).to_string());
    hex::encode(digest.finalize())
}

pub async fn create_draft(
    firm_id: i64,
    opportunity_id: i64,
    actor: i64,
    terms: &ProposalTerms,
    source: Option<&Proposal>,
) -> laravel::Result<i64> {
    let (series_id, version) = next_version(firm_id, opportunity_id, source).await?;
    let terms = crypt::encrypt(terms)?;
    let id = query!(
        "INSERT INTO proposals (firm_id, opportunity_id, created_by, terms, series_id, version)
            VALUES ({firm_id}, {opportunity_id}, {actor}, {terms}, {series_id}, {version}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))?;
    log(
        firm_id,
        opportunity_id,
        id,
        Some(actor),
        ProposalEventKind::Created,
        json!({"version": version}),
    )
    .await?;
    Ok(id)
}

/// The series and version of a new draft: a revision continues the series of the latest issued proposal.
async fn next_version(
    firm_id: i64,
    opportunity_id: i64,
    source: Option<&Proposal>,
) -> laravel::Result<(Option<i64>, i32)> {
    let Some(source) = source else {
        return Ok((None, 1));
    };
    let series_id = source.series_id.unwrap_or(source.id);
    let latest = query!(
        "SELECT id FROM proposals WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id}
                   AND COALESCE(series_id, id) = {series_id} ORDER BY version DESC LIMIT 1"
    )
    .scalar::<i64>()
    .await?;
    if source.status == "draft" || latest != Some(source.id) {
        return Err(field_error(
            "proposal",
            "Crie a revisão a partir da última versão emitida.",
        ));
    }
    let version = source.version.checked_add(1).ok_or_else(|| laravel::abort(409))?;
    Ok((Some(series_id), version))
}
