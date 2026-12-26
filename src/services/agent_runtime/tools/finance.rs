//! Financeiro: a case's fees, events and expenses, and the firm's open titles in a period.

use std::collections::HashMap;

use laravel::time::civil::Date;

use crate::models::{CaseExpense, CaseFeeAgreement, CaseFeeEvent, FinancePolicy};
use crate::services::agent_runtime::case_context::visible_case_titles;
use crate::services::case_fees::{self, Validity};
use crate::services::finance::{self, FinanceTitle};
use crate::support::local_time::local_today;
use crate::support::money::Money;

use super::*;

const DEFAULT_DAYS: i64 = 30;
const MAX_DAYS: i64 = 90;
const NO_PERMISSION: &str = "Permissão finance.view necessária para consultar dados financeiros.";
const TITLE_LIMIT: i64 = 20;
const TITLE_KINDS: &[&str] = &["receber", "pagar"];

pub(super) const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "get_case_financial_summary",
        title: "Consultando o financeiro do processo",
        description: "Lê resumo financeiro do processo (acordos de honorários, eventos e despesas). Só os acordos com \
                      in_force true valem hoje, e podem ser vários ao mesmo tempo. ends_before é o primeiro dia sem \
                      o acordo, passado ou futuro. never_applied true: foi substituído antes de começar. Pausas \
                      da cobrança não aparecem aqui.",
        input_schema: cases::case_id_schema,
        effect: ToolEffect::Read,
        permission: Some("finance.view"),
        module: "financeiro",
        run: |ctx, args| Box::pin(case_financial_summary(ctx, args)),
    },
    ToolSpec {
        name: "resumo_financeiro",
        title: "Consultando o financeiro do escritório",
        description: "Soma os títulos em aberto a receber e a pagar do escritório que vencem em um período de até 90 \
                      dias, e os já vencidos.",
        input_schema: period_schema,
        effect: ToolEffect::Read,
        permission: Some("finance.view"),
        module: "financeiro",
        run: |ctx, args| Box::pin(firm_summary(ctx, args)),
    },
    ToolSpec {
        name: "listar_titulos_abertos",
        title: "Consultando os títulos em aberto",
        description: "Lista os títulos em aberto a receber ou a pagar do escritório, do vencimento mais antigo para o \
                      mais novo, com categoria, contato, parcela e saldo. Para totais, use resumo_financeiro.",
        input_schema: open_titles_schema,
        effect: ToolEffect::Read,
        permission: Some("finance.view"),
        module: "financeiro",
        run: |ctx, args| Box::pin(open_titles(ctx, args)),
    },
];

fn open_titles_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": TITLE_KINDS, "description": "receber (contas a receber) ou pagar" },
            "overdue_only": { "type": "boolean", "description": "true para só os vencidos; padrão: false" },
            "limit": { "type": "integer", "description": "Máximo de títulos, de 1 a 20" }
        },
        "required": ["kind"]
    })
}

fn period_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "from": { "type": "string", "description": "Primeiro vencimento, AAAA-MM-DD (padrão: hoje)" },
            "to": { "type": "string", "description": "Último vencimento, AAAA-MM-DD (padrão: 30 dias depois)" }
        }
    })
}

async fn case_financial_summary(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    let allowed = FinancePolicy::view(ctx.user, ctx.firm_id).await;
    let open_case = cases::require_open_case(ctx, args, allowed, NO_PERMISSION).await?;

    let (agreements, events, expenses) = case_records(ctx.firm_id, open_case.id).await?;
    let ref_key = format!("financeiro:{}", open_case.id);
    let citation = ToolCitation::internal(
        ref_key.clone(),
        "financeiro",
        open_case.id,
        format!("Financeiro do processo #{}", open_case.id),
        format!("/erp/juridico/cases/{}", open_case.id),
    );
    let result = json!({
        "source_ref": ref_key,
        "legal_case_id": open_case.id,
        "currency": open_case.currency,
        "contracted_fee_cents": open_case.contracted_fee_cents,
        "cause_value_cents": open_case.cause_value_cents,
        "agreements": agreements,
        "fee_events": events,
        "expenses": expenses,
    });
    let citations = vec![citation, cases::citation_of(open_case.id, &open_case.title)];
    Ok(ToolExecutionOutput::for_case(result, citations, open_case.id))
}

async fn case_records(firm_id: i64, case_id: i64) -> laravel::Result<(Vec<Value>, Vec<Value>, Vec<Value>)> {
    let agreements = CaseFeeAgreement::query()
        .filter(CaseFeeAgreement::firm_id.eq(firm_id) & CaseFeeAgreement::legal_case_id.eq(case_id))
        .order_by(CaseFeeAgreement::id.desc())
        .limit(10)
        .get()
        .await?;
    let events = CaseFeeEvent::query()
        .filter(CaseFeeEvent::firm_id.eq(firm_id) & CaseFeeEvent::legal_case_id.eq(case_id))
        .order_by(CaseFeeEvent::id.desc())
        .limit(20)
        .get()
        .await?;
    let (validities, today) = (case_fees::case_validities(firm_id, case_id).await?, local_today()?);
    let expenses = CaseExpense::query()
        .filter(CaseExpense::firm_id.eq(firm_id) & CaseExpense::legal_case_id.eq(case_id))
        .order_by(CaseExpense::id.desc())
        .limit(20)
        .get()
        .await?;
    Ok((
        agreements
            .iter()
            .map(|own| fee_agreement_json(own, validities.get(&own.id), today))
            .collect(),
        events.iter().map(fee_event_json).collect(),
        expenses.iter().map(expense_json).collect(),
    ))
}

async fn require_finance_view(ctx: &ToolContext<'_>) -> Result<(), ToolStop> {
    if FinancePolicy::view(ctx.user, ctx.firm_id).await {
        return Ok(());
    }
    Err(denied_output(NO_PERMISSION).into())
}

async fn firm_summary(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    require_finance_view(ctx).await?;
    let (from, to) = period_arg(args, DEFAULT_DAYS, MAX_DAYS)?;
    let receivable = visible_summary_titles(ctx, finance::titles(ctx.firm_id, "receber").await?).await?;
    let payable = visible_summary_titles(ctx, finance::titles(ctx.firm_id, "pagar").await?).await?;

    let ref_key = "financeiro:0";
    let result = json!({
        "source_ref": ref_key,
        "from": from.to_string(),
        "to": to.to_string(),
        "receivable": totals(&receivable, from, to),
        "payable": totals(&payable, from, to),
        "note": "open_in_period soma o saldo dos títulos em aberto que vencem no período. overdue soma os vencidos até \
                 hoje, de qualquer data. Repita os valores como estão, sem recalcular.",
    });
    let citation = ToolCitation::internal(
        ref_key.to_string(),
        "financeiro",
        0,
        "Resumo financeiro do escritório".to_string(),
        "/erp/financeiro/titulos?kind=receber".to_string(),
    );
    Ok(ToolExecutionOutput::cited(result, vec![citation]))
}

async fn visible_summary_titles(
    ctx: &ToolContext<'_>,
    titles: Vec<FinanceTitle>,
) -> laravel::Result<Vec<FinanceTitle>> {
    if !ctx.unsealed_only || titles.is_empty() {
        return Ok(titles);
    }
    let refs: Vec<&FinanceTitle> = titles.iter().collect();
    let (cases, invoice_cases) = load_title_case_visibility(ctx, &refs).await?;
    Ok(titles
        .into_iter()
        .filter(|t| is_title_on_open_cases(t, &cases, &invoice_cases))
        .collect())
}

async fn load_title_case_visibility(
    ctx: &ToolContext<'_>,
    titles: &[&FinanceTitle],
) -> laravel::Result<(HashMap<i64, Option<String>>, HashMap<i64, Vec<i64>>)> {
    let title_ids: Vec<i64> = titles.iter().map(|t| t.id).collect();
    let invoice_cases = if ctx.unsealed_only {
        finance::invoice_title_case_ids(ctx.firm_id, &title_ids).await?
    } else {
        HashMap::new()
    };
    let mut case_ids: Vec<i64> = titles.iter().filter_map(|t| t.legal_case_id).collect();
    case_ids.extend(invoice_cases.values().flat_map(|ids| ids.iter().copied()));
    case_ids.sort_unstable();
    case_ids.dedup();
    let cases = if case_ids.is_empty() {
        HashMap::new()
    } else {
        visible_case_titles(ctx.user, ctx.firm_id, Some(&case_ids)).await?
    };
    Ok((cases, invoice_cases))
}

fn is_title_on_open_cases(
    title: &FinanceTitle,
    cases: &HashMap<i64, Option<String>>,
    invoice_cases: &HashMap<i64, Vec<i64>>,
) -> bool {
    if !on_open_case(title, cases) {
        return false;
    }
    let Some(linked) = invoice_cases.get(&title.id) else {
        return true;
    };
    linked
        .iter()
        .all(|case_id| cases.get(case_id).is_some_and(Option::is_some))
}

/// Sums only: no description, client or case of a title leaves here, so titles of sealed cases may count.
fn totals(titles: &[FinanceTitle], from: Date, to: Date) -> Value {
    let (from, to) = (from.to_string(), to.to_string());
    let due: Vec<&FinanceTitle> = titles
        .iter()
        .filter(|title| is_open(title) && title.due_on >= from && title.due_on <= to)
        .collect();
    let overdue: Vec<&FinanceTitle> = titles.iter().filter(|title| title.overdue).collect();
    json!({
        "open_in_period": outstanding(&due),
        "open_in_period_count": due.len(),
        "overdue": outstanding(&overdue),
        "overdue_count": overdue.len(),
    })
}

fn is_open(title: &FinanceTitle) -> bool {
    matches!(title.status.as_str(), "aberto" | "parcial")
}

fn outstanding(titles: &[&FinanceTitle]) -> String {
    let cents = titles
        .iter()
        .filter_map(|title| title.outstanding_cents.parse::<i64>().ok())
        .sum();
    Money::brl(cents).format_pt_br()
}

/// Titles of a case the user can't open are only counted, as the finance page shows them as "Processo restrito". The
/// description stays out: it may hold anything a person typed.
async fn open_titles(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    require_finance_view(ctx).await?;
    let wrong_kind = "Informe kind: receber ou pagar.";
    let kind = choice_arg(args, "kind", TITLE_KINDS, wrong_kind)?.ok_or_else(|| error_output(wrong_kind))?;
    let overdue_only = bool_arg(args, "overdue_only", false);
    let titles = finance::titles(ctx.firm_id, &kind).await?;
    let wanted: Vec<&FinanceTitle> = titles
        .iter()
        .filter(|title| is_open(title) && (title.overdue || !overdue_only))
        .collect();
    let (cases, invoice_cases) = load_title_case_visibility(ctx, &wanted).await?;
    let open: Vec<&FinanceTitle> = wanted
        .iter()
        .copied()
        .filter(|title| is_title_on_open_cases(title, &cases, &invoice_cases))
        .collect();

    let limit = limit_arg(args, TITLE_LIMIT, TITLE_LIMIT) as usize;
    let restricted_count = if ctx.unsealed_only {
        0
    } else {
        wanted.len() - open.len()
    };
    let mut output = listed_titles(&open[..open.len().min(limit)], &cases);
    output.result = json!({
        "kind": kind,
        "total": open.len(),
        "titles": output.result,
        "restricted_count": restricted_count,
        "note": "outstanding é o saldo em aberto: repita os valores como estão, sem somar. restricted_count são títulos \
                 de processos restritos, que devem ser consultados no Financeiro.",
    });
    Ok(output)
}

fn on_open_case(title: &FinanceTitle, cases: &HashMap<i64, Option<String>>) -> bool {
    match title.legal_case_id {
        Some(case_id) => cases.get(&case_id).is_some_and(Option::is_some),
        None => true,
    }
}

fn listed_titles(titles: &[&FinanceTitle], cases: &HashMap<i64, Option<String>>) -> ToolExecutionOutput {
    let mut output = ToolExecutionOutput::bare("ok", Value::Null);
    let mut entries = Vec::with_capacity(titles.len());
    for title in titles {
        entries.push(title_entry(title, cases));
        output.citations.push(title_citation(title));
        output.touched_case_ids.extend(title.legal_case_id);
        output.touched_sources.extend(title.contact_id.map(crm::contact_source));
    }
    cases::append_case_citations(
        &mut output.citations,
        titles.iter().filter_map(|t| t.legal_case_id),
        cases,
    );
    append_title_contacts(&mut output.citations, titles);
    output.result = Value::Array(entries);
    output
}

fn append_title_contacts(citations: &mut Vec<ToolCitation>, titles: &[&FinanceTitle]) {
    for title in titles {
        let Some((id, name)) = title.contact_id.zip(title.contact_name.as_deref()) else {
            continue;
        };
        let key = format!("contato:{id}");
        if !citations.iter().any(|c| c.ref_key == key) {
            citations.push(crm::contact_citation(id, name));
        }
    }
}

fn title_citation(title: &FinanceTitle) -> ToolCitation {
    ToolCitation::internal(
        format!("titulo:{}", title.id),
        "titulo",
        title.id,
        format!("Título #{}: {}", title.id, title.category_name),
        format!("/erp/financeiro/titulos?kind={}", title.kind),
    )
}

fn title_entry(title: &FinanceTitle, cases: &HashMap<i64, Option<String>>) -> Value {
    let installment = title.installment_index.zip(title.installment_total);
    json!({
        "source_ref": format!("titulo:{}", title.id),
        "id": title.id,
        "category": title.category_name,
        "contact": title.contact_id.map(|id| json!({ "id": id, "name": title.contact_name })),
        "due_on": title.due_on,
        "overdue": title.overdue,
        "outstanding": outstanding(&[title]),
        "installment": installment.map(|(index, total)| format!("{index}/{total}")),
        "legal_case_id": title.legal_case_id,
        "case_title": title.legal_case_id.and_then(|id| cases.get(&id)),
    })
}

/// A case can have several fees at once, and the newest version is often not the only one that counts.
fn fee_agreement_json(a: &CaseFeeAgreement, days: Option<&Validity>, today: Date) -> Value {
    json!({
        "in_force": days.is_some_and(|days| days.covers(today)),
        "ends_before": days.and_then(|days| days.until).map(|day| day.to_string()),
        "never_applied": days.is_none(),
        "id": a.id,
        "fee_kind": a.fee_kind,
        "amount_cents": a.amount_cents,
        "success_bps": a.success_bps,
        "minimum_cents": a.minimum_cents,
        "effective_on": a.effective_on.to_string(),
    })
}

fn fee_event_json(e: &CaseFeeEvent) -> Value {
    json!({
        "id": e.id,
        "event_kind": e.event_kind,
        "amount_cents": e.amount_cents,
        "stage": e.stage,
        "recognition_on": e.recognition_on.to_string(),
    })
}

fn expense_json(ex: &CaseExpense) -> Value {
    json!({
        "id": ex.id,
        "incurred_on": ex.incurred_on.to_string(),
        "amount_cents": ex.amount_cents,
        "reimbursable": ex.reimbursable,
        "status": ex.status,
    })
}
