//! Proposal terms, issuance, versioning and lifecycle for CRM rules 6 and 10–14.
use laravel::db::{self, query};
use laravel::time::{ToSpan, civil::Date};
use laravel::{crypt, now};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::events::ProposalChanged;
use crate::models::opportunity::Opportunity;
use crate::models::proposal::{Proposal, ProposalEventKind};
use crate::models::seccional_fee_minimum::SeccionalFeeMinimum;
use crate::models::{Firm, record_activity};
use crate::services::crm_funnel::field_error;
use crate::services::follow_ups::{on_or_after_business_day, sao_paulo_date};
use crate::support::fees::{Assessment, FeeInput, Severity, assess};
use crate::support::oab::is_oab_section;

pub const DEFAULT_VALIDITY: u16 = 15;
const MAX_VALIDITY: u16 = 3650;
const REQUIRED_TERMS: &str = "CED, art. 48, § 1º; EOAB, arts. 22–24-A";

#[derive(Clone, Debug, Deserialize, Serialize, laravel::validation::Validate)]
#[serde(default, deny_unknown_fields)]
pub struct ProposalTerms {
    pub fee: FeeInput,
    pub object: String,
    pub scope: Option<Scope>,
    pub instance: String,
    pub payment: String,
    pub expenses_included: Option<bool>,
    pub court_costs_included: Option<bool>,
    pub settlement: String,
    pub sucumbencia: String,
    pub adjustment_termination: String,
    pub validity_days: Option<u16>,
    pub service_uf: Option<String>,
    pub minimum_id: Option<i64>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, laravel::prelude::Enum)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    All,
    Specific,
}

impl Default for ProposalTerms {
    fn default() -> Self {
        Self {
            fee: FeeInput::default(),
            object: String::new(),
            scope: None,
            instance: String::new(),
            payment: String::new(),
            expenses_included: None,
            court_costs_included: None,
            settlement: String::new(),
            sucumbencia: "Os honorários de sucumbência pertencem ao advogado, salvo ajuste expresso em contrário."
                .into(),
            adjustment_termination: String::new(),
            validity_days: Some(DEFAULT_VALIDITY),
            service_uf: None,
            minimum_id: None,
        }
    }
}

impl ProposalTerms {
    pub fn validate_size(&self) -> laravel::Result<()> {
        if [
            &self.object,
            &self.instance,
            &self.payment,
            &self.settlement,
            &self.sucumbencia,
            &self.adjustment_termination,
        ]
        .into_iter()
        .any(|text| text.chars().count() > 4000)
        {
            return Err(field_error("terms", "Use até 4.000 caracteres por cláusula."));
        }
        if self.service_uf.as_deref().is_some_and(|uf| !is_oab_section(uf)) {
            return Err(field_error("terms", "Selecione uma UF válida."));
        }
        Ok(())
    }

    fn check_required(&self, parties: &Parties, assessment: &mut Assessment) {
        for (missing, code, message) in [
            (
                parties.client.trim().is_empty(),
                "client",
                "Informe o nome do cliente no cadastro do contato.",
            ),
            (
                parties.oab.is_none(),
                "oab",
                "Cadastre a inscrição ativa na OAB do advogado responsável.",
            ),
            (
                self.object.trim().is_empty(),
                "object",
                "Descreva o objeto da proposta.",
            ),
            (
                self.scope.is_none() || matches!(self.scope, Some(Scope::Specific)) && self.instance.trim().is_empty(),
                "scope",
                "Informe o alcance do patrocínio e, quando limitada, a instância.",
            ),
            (
                self.payment.trim().is_empty(),
                "payment",
                "Informe as condições de pagamento.",
            ),
            (
                self.expenses_included.is_none(),
                "expenses",
                "Indique se as despesas estão incluídas.",
            ),
            (
                self.court_costs_included.is_none(),
                "court_costs",
                "Indique se as custas judiciais estão incluídas.",
            ),
            (
                self.settlement.trim().is_empty(),
                "settlement",
                "Descreva o efeito de um acordo sobre os honorários.",
            ),
            (
                self.sucumbencia.trim().is_empty(),
                "sucumbencia",
                "Preencha a cláusula de sucumbência.",
            ),
            (
                self.adjustment_termination.trim().is_empty(),
                "adjustment_termination",
                "Preencha a cláusula de reajuste e rescisão.",
            ),
        ] {
            if missing {
                assessment.block(code, message, REQUIRED_TERMS);
            }
        }
        if !self
            .validity_days
            .is_some_and(|days| (1..=MAX_VALIDITY).contains(&days))
        {
            assessment.block(
                "validity_days",
                "Informe a validade entre 1 e 3.650 dias corridos.",
                "CC, arts. 132, 427 e 428",
            );
        }
    }
}

#[derive(db::FromRow, Serialize)]
pub struct Parties {
    pub client: String,
    pub firm: String,
    pub lawyer: Option<String>,
    pub oab: Option<String>,
}

#[derive(Serialize)]
pub struct Review {
    pub parties: Parties,
    pub assessment: Assessment,
    pub minimum: Option<SeccionalFeeMinimum>,
    pub service_uf: Option<String>,
}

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
    let (firm_id, contact_id) = (firm.id, opportunity.contact_id);
    let member_id = opportunity.responsible_member_id;
    let mut parties = query!(
        "SELECT contact.name AS client, firm.name AS firm, lawyer.name AS lawyer, registration.oab
         FROM contacts AS contact JOIN firms AS firm ON firm.id = contact.firm_id
         LEFT JOIN LATERAL (
             SELECT member.user_id, users.name FROM firm_user AS member
             JOIN profiles ON profiles.id = member.profile_id
             JOIN users ON users.id = member.user_id
             WHERE member.firm_id = {firm_id} AND member.active
                AND profiles.name IN ('Administrator', 'AutonomousLawyer')
                AND CASE WHEN {member_id}::bigint IS NULL THEN member.user_id = {author} ELSE member.id = {member_id} END
         ) AS lawyer ON true
         LEFT JOIN LATERAL (
            SELECT 'OAB/' || state || ' ' || number AS oab FROM member_oab_registrations
             WHERE firm_id = {firm_id} AND user_id = lawyer.user_id AND active
             ORDER BY (state = {service_uf}) DESC NULLS LAST, (kind = 'principal') DESC, id LIMIT 1
         ) AS registration ON true
         WHERE contact.firm_id = {firm_id} AND contact.id = {contact_id}"
    ).select_as::<Parties>().await?.into_iter().next().ok_or_else(|| laravel::abort(404))?;
    if let Some(identity) = firm.published_site_identity()
        && let Some(registration) = identity
            .registrations
            .iter()
            .find(|registration| Some(registration.state.as_str()) == service_uf.as_deref())
            .or_else(|| identity.registrations.first())
    {
        parties.lawyer = identity.responsible_name.clone();
        parties.oab = Some(format!("OAB/{} {}", registration.state, registration.number));
    }
    terms.check_required(&parties, &mut assessment);
    Ok(Review {
        parties,
        assessment,
        minimum,
        service_uf,
    })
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
    let (series_id, version) = match source {
        Some(source) => {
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
            (
                Some(series_id),
                source.version.checked_add(1).ok_or_else(|| laravel::abort(409))?,
            )
        }
        None => (None, 1),
    };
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

pub async fn issue(
    proposal: &Proposal,
    actor: i64,
    today: Date,
    review: &Review,
    codes: &[String],
    terms: &ProposalTerms,
) -> laravel::Result<()> {
    if proposal.status != "draft" || review.assessment.blocked() {
        return Err(field_error(
            "proposal",
            "Resolva os bloqueios antes de registrar o envio.",
        ));
    }
    let warnings = review
        .assessment
        .findings
        .iter()
        .filter(|finding| finding.severity == Severity::Warn);
    let expected: Vec<_> = warnings.map(|finding| finding.code).collect();
    if codes.len() != expected.len() || expected.iter().any(|code| !codes.iter().any(|c| c == code)) {
        return Err(field_error(
            "confirmations",
            "Confirme todos os avisos desta versão antes de registrar o envio.",
        ));
    }
    let valid_until = valid_until(today, terms.validity_days.unwrap_or_default())?;
    let issuance = crypt::encrypt(json!({
        "review": review,
        "confirmation": {"user_id": actor, "codes": expected, "recorded_at": now().timestamp()},
    }))?;
    let (id, firm_id, opportunity_id) = (proposal.id, proposal.firm_id, proposal.opportunity_id);
    query!(
        "UPDATE proposals SET status = 'sent', sent_on = {today}, valid_until = {valid_until}, issuance = {issuance}
         WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id} AND id = {id} AND status = 'draft'"
    )
    .update()
    .await?;
    let amounts = &review.assessment;
    if !expected.is_empty() {
        log(firm_id, opportunity_id, id, Some(actor), ProposalEventKind::Confirmed, json!({
            "codes": expected, "contractual_cents": amounts.contractual_cents, "minimum_cents": amounts.minimum_cents,
            "combined_cents": amounts.combined_cents,
        })).await?;
    }
    log(
        firm_id,
        opportunity_id,
        id,
        Some(actor),
        ProposalEventKind::Sent,
        json!({
            "contractual_cents": amounts.contractual_cents, "version": proposal.version,
        }),
    )
    .await
}

/// A conditional update claims expiry exactly once, including concurrent reads.
pub async fn expire(firm_id: i64, opportunity_id: i64, today: Date) -> laravel::Result<()> {
    db::transaction(async |_| {
        let expired = query!(
            "UPDATE proposals SET status = 'expired', resolved_on = {today}
             WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id}
             AND status = 'sent' AND valid_until < {today} RETURNING id"
        )
        .select_as::<Expired>()
        .await?;
        for row in expired {
            log(
                firm_id,
                opportunity_id,
                row.id,
                None,
                ProposalEventKind::Expired,
                json!({}),
            )
            .await?;
        }
        Ok(())
    })
    .await
}

#[derive(db::FromRow)]
struct Expired {
    id: i64,
}

pub async fn resolve(proposal: &Proposal, actor: i64, today: Date, accepted: bool) -> laravel::Result<()> {
    let (id, firm_id, opportunity_id) = (proposal.id, proposal.firm_id, proposal.opportunity_id);
    let status = if accepted { "accepted" } else { "rejected" };
    let kind = if accepted {
        ProposalEventKind::Accepted
    } else {
        ProposalEventKind::Rejected
    };
    let updated = query!(
        "UPDATE proposals SET status = {status}, resolved_on = {today}
         WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id} AND id = {id}
             AND status = 'sent' AND valid_until >= {today} RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    if updated.is_none() {
        return Err(field_error(
            "proposal",
            "Registre a resposta em uma proposta enviada e dentro da validade.",
        ));
    }
    log(firm_id, opportunity_id, id, Some(actor), kind, json!({})).await
}

async fn log(
    firm_id: i64,
    opportunity_id: i64,
    id: i64,
    actor: Option<i64>,
    kind: ProposalEventKind,
    metadata: Value,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        actor,
        kind.action(),
        Some("Proposal"),
        Some(id),
        metadata,
    )
    .await?;
    ProposalChanged {
        firm_id,
        opportunity_id,
        proposal_id: id,
        actor_user_id: actor,
        kind,
    }
    .dispatch()
    .await?;
    Ok(())
}
