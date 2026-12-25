//! Prazos: deadlines as the deterministic engine stored them (AGENTS.md §5.5). Nothing here computes or changes a date.

use std::collections::{HashMap, HashSet};

use laravel::time::ToSpan;
use laravel::time::civil::Date;

use crate::models::deadline::kind_name;
use crate::models::{Deadline, DeadlinePolicy, LegalCase, PublicationReview};
use crate::services::agent_runtime::case_context::{open_case_ids, visible_case_titles};
use crate::services::deadline_listing::open_first;
use crate::support::deadlines::DeadlineKind;
use crate::support::legal_notes::shown_citation;
use crate::support::local_time::local_today;
use crate::support::practice_areas::CRIMINAL_AREA;

use super::*;

const DEFAULT_DAYS: i64 = 7;
const MAX_DAYS: i64 = 60;
const MAX_LISTED: u64 = 30;
/// Never a date of the assistant's own, and never "calculated" for one that a person set (#519).
const DATES_NOTE: &str = "Repita as datas como estão. Elas vêm do motor de prazos, exceto quando date_set_by_hand é \
                          true: essas foram informadas por uma pessoa, com base em decisão ou acordo.";

pub(super) const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "list_case_deadlines",
        title: "Consultando os prazos do processo",
        description: "Lista os prazos processuais civis, processuais penais e materiais do processo como estão no \
                      sistema: primeiro os em aberto, do mais próximo ao mais distante, depois os encerrados. truncated \
                      diz se a lista foi cortada. civil_count_in_criminal_case = true é um prazo de processo penal \
                      contado em dias úteis: avise que a data pode ser tarde demais e que precisa ser corrigida em \
                      Prazos.",
        input_schema: cases::case_id_schema,
        effect: ToolEffect::Read,
        permission: Some("law.cases.view"),
        module: "prazos",
        run: |ctx, args| Box::pin(case_deadlines(ctx, args)),
    },
    ToolSpec {
        name: "listar_prazos_abertos",
        title: "Consultando os prazos em aberto",
        description: "Lista os prazos em aberto dos processos visíveis ao usuário que vencem nos próximos dias, e \
                      também os já vencidos. As datas interna e fatal são as registradas no sistema.",
        input_schema: open_deadlines_schema,
        effect: ToolEffect::Read,
        permission: Some("law.cases.view"),
        module: "prazos",
        run: |ctx, args| Box::pin(open_deadlines(ctx, args)),
    },
];

fn open_deadlines_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "days": {
                "type": "integer",
                "description": "Quantos dias à frente consultar, de 1 a 60 (padrão 7)"
            }
        }
    })
}

async fn case_deadlines(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    let allowed = DeadlinePolicy::view_any(ctx.user, ctx.firm_id).await;
    let denial = "Permissão law.cases.view necessária para consultar prazos.";
    let open_case = cases::require_open_case(ctx, args, allowed, denial).await?;
    let case_id = open_case.id;

    let scope = Deadline::firm_id.eq(ctx.firm_id) & Deadline::legal_case_id.eq(case_id);
    let listed = open_first(scope, MAX_LISTED).await?;
    let (total, truncated) = (listed.total, listed.truncated());
    let criminal = !criminal_case_ids(ctx.firm_id, vec![case_id]).await?.is_empty();
    let mut citations = Vec::new();
    let mut items = Vec::new();
    for deadline in listed.deadlines {
        if !DeadlinePolicy::view(ctx.user, &deadline).await {
            continue;
        }
        citations.push(deadline_citation(&deadline));
        items.push(deadline_entry(&deadline, criminal));
    }
    citations.push(cases::citation_of(open_case.id, &open_case.title));
    Ok(ToolExecutionOutput::for_case(
        json!({
            "legal_case_id": case_id,
            "total": total,
            "truncated": truncated,
            "deadlines": items,
            "note": DATES_NOTE,
        }),
        citations,
        case_id,
    ))
}

async fn open_deadlines(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    if !DeadlinePolicy::view_any(ctx.user, ctx.firm_id).await {
        return Err(denied_output("Permissão law.cases.view necessária para consultar prazos.").into());
    }
    let days = int_arg(args, "days").unwrap_or(DEFAULT_DAYS);
    if !(1..=MAX_DAYS).contains(&days) {
        return Err(error_output(&format!("Informe days entre 1 e {MAX_DAYS}.")).into());
    }
    let today = local_today()?;
    let until = today.saturating_add(days.days());

    // The internal date counts too: work is due then, before the fatal date.
    let due = Deadline::open_visible_to(ctx.user.id, ctx.firm_id)
        & (Deadline::soft_deadline.le(until) | Deadline::fatal_deadline.le(until));
    let in_open_cases = due.clone() & Deadline::legal_case_id.is_in(open_case_ids(ctx.user, ctx.firm_id));
    let total = Deadline::query().filter(in_open_cases.clone()).count().await?;
    let restricted = if ctx.unsealed_only {
        0
    } else {
        Deadline::query().filter(due).count().await?.saturating_sub(total)
    };
    let deadlines = Deadline::query()
        .filter(in_open_cases)
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .limit(MAX_LISTED)
        .get()
        .await?;

    let listing = Listing::load(ctx, today, &deadlines).await?;
    Ok(open_deadlines_output(
        &listing,
        &deadlines,
        (today, until),
        (total, restricted),
    ))
}

fn open_deadlines_output(
    listing: &Listing,
    deadlines: &[Deadline],
    (today, until): (Date, Date),
    (total, restricted): (u64, u64),
) -> ToolExecutionOutput {
    let mut output = ToolExecutionOutput::cited(Value::Null, deadlines.iter().map(deadline_citation).collect());
    cases::append_case_citations(
        &mut output.citations,
        deadlines.iter().map(|d| d.legal_case_id),
        &listing.case_titles,
    );
    output.touched_case_ids = listing.case_titles.keys().copied().collect();
    output.result = json!({
        "today": today.to_string(),
        "until": until.to_string(),
        "total": total,
        "truncated": total > MAX_LISTED,
        "deadlines": deadlines.iter().map(|deadline| listing.entry(deadline)).collect::<Vec<_>>(),
        "restricted_count": restricted,
        "note": format!(
            "{DATES_NOTE} restricted_count são prazos de processos restritos, que devem ser consultados no módulo \
             Prazos. civil_count_in_criminal_case = true é um prazo de processo penal contado em dias úteis: avise que \
             a data pode ser tarde demais e que precisa ser corrigida em Prazos."
        ),
    });
    output
}

/// What a listed deadline needs besides its own row.
struct Listing {
    today: Date,
    user_id: i64,
    case_titles: HashMap<i64, Option<String>>,
    /// Deadlines whose publication changed and waits for a lawyer's decision (#91).
    under_review: HashSet<i64>,
    criminal_cases: HashSet<i64>,
}

impl Listing {
    async fn load(ctx: &ToolContext<'_>, today: Date, deadlines: &[Deadline]) -> laravel::Result<Self> {
        let case_ids: Vec<i64> = deadlines.iter().map(|deadline| deadline.legal_case_id).collect();
        let reviews = PublicationReview::pending_by_deadline(ctx.firm_id).await?;
        Ok(Self {
            today,
            user_id: ctx.user.id,
            case_titles: visible_case_titles(ctx.user, ctx.firm_id, Some(&case_ids)).await?,
            under_review: reviews.into_keys().collect(),
            criminal_cases: criminal_case_ids(ctx.firm_id, case_ids).await?,
        })
    }

    fn entry(&self, deadline: &Deadline) -> Value {
        json!({
            "source_ref": format!("prazo:{}", deadline.id),
            "id": deadline.id,
            "title": deadline.title,
            "kind": deadline.kind,
            "civil_count_in_criminal_case": self.criminal_cases.contains(&deadline.legal_case_id)
                && counted_as_civil(deadline),
            "soft_deadline": deadline.soft_deadline.to_string(),
            "fatal_deadline": deadline.fatal_deadline.to_string(),
            "date_set_by_hand": deadline.hand_basis.is_some(),
            "overdue": deadline.fatal_deadline < self.today,
            "workflow_status": deadline.workflow(),
            "assigned_to_user": deadline.assignee_id == Some(self.user_id),
            "publication_under_review": self.under_review.contains(&deadline.id),
            "legal_case_id": deadline.legal_case_id,
            "case_title": self.case_titles.get(&deadline.legal_case_id),
        })
    }
}

/// Criminal procedure counts calendar days (CPP Art. 798), so this date can be too late (#519).
fn counted_as_civil(deadline: &Deadline) -> bool {
    deadline.kind == kind_name(DeadlineKind::Procedural) && deadline.hand_basis.is_none()
}

async fn criminal_case_ids(firm_id: i64, case_ids: Vec<i64>) -> laravel::Result<HashSet<i64>> {
    let ids = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.is_in(case_ids))
        .filter(LegalCase::practice_area.eq(CRIMINAL_AREA))
        .pluck(LegalCase::id)
        .await?;
    Ok(ids.into_iter().collect())
}

fn deadline_citation(deadline: &Deadline) -> ToolCitation {
    ToolCitation::internal(
        format!("prazo:{}", deadline.id),
        "prazo",
        deadline.id,
        format!("Prazo #{}: {}", deadline.id, deadline.title),
        format!("/erp/juridico/prazos/{}", deadline.id),
    )
}

fn deadline_entry(deadline: &Deadline, criminal_case: bool) -> Value {
    let rule_version = deadline
        .calculation
        .as_ref()
        .and_then(|c| c.get("rule_version"))
        .and_then(Value::as_str);
    json!({
        "source_ref": format!("prazo:{}", deadline.id),
        "id": deadline.id,
        "title": deadline.title,
        "kind": deadline.kind,
        "civil_count_in_criminal_case": criminal_case && counted_as_civil(deadline),
        "availability_date": deadline.availability_date.map(|v| v.to_string()),
        "publication_date": deadline.publication_date.map(|v| v.to_string()),
        "soft_deadline": deadline.soft_deadline.to_string(),
        "fatal_deadline": deadline.fatal_deadline.to_string(),
        "date_set_by_hand": deadline.hand_basis.is_some(),
        "workflow_status": deadline.workflow_status,
        "completed_at": deadline.completed_at.map(|v| v.to_string()),
        "cancelled_at": deadline.cancelled_at.map(|v| v.to_string()),
        "rule_version": rule_version,
        "legal_basis": cited_articles(deadline),
    })
}

/// The articles the stored trail cites, each once, in the words a page shows: the assistant explains the deadline
/// with these, never with articles of its own (#429).
fn cited_articles(deadline: &Deadline) -> Vec<String> {
    let trail = deadline.calculation.as_ref().and_then(|c| c.get("trail"));
    let steps = trail.and_then(Value::as_array).into_iter().flatten();
    let mut cited: Vec<String> = Vec::new();
    for basis in steps.filter_map(|step| step.get("legal_basis").and_then(Value::as_str)) {
        let shown = shown_citation(basis);
        if !cited.contains(&shown) {
            cited.push(shown);
        }
    }
    cited
}
