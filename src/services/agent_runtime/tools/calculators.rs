//! Calculadoras Jurídicas: the deterministic calculators (ADR 0070). The model chooses the inputs, never the result.

use crate::http::handlers::law::calculators::{calc_error, date, money, optional_money, percent};
use crate::models::FirmUser;
use crate::services::calculators::severance::{SeveranceInput, SeveranceItem, severance};
use crate::services::calculators::{AmortizationSystem, Installment, USE_PERMISSION, installment_plan, percentage_fee};
use crate::support::money::Money;

use super::propose::refusal;
use super::*;

const SOURCE: &str = "calculadora:0";
const DISCLAIMER: &str = "Simulação, não substitui parecer jurídico. Repita os valores como estão, sem recalcular.";
/// The premises the calculator page shows (`i18n/calculadoras.ts`).
const SEVERANCE_PREMISES: &str = "Dispensa sem justa causa, com aviso prévio indenizado de 30 dias mais 3 por ano \
    completo após o primeiro, até 90. Não incluídos: férias vencidas, horas extras, adicionais, médias de variáveis, \
    INSS e IRRF.";

pub(super) const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "calcular_honorarios",
        title: "Calculando honorários",
        description: "Calcula honorários percentuais sobre um valor-base informado pelo usuário.",
        input_schema: fee_schema,
        effect: ToolEffect::Read,
        permission: Some(USE_PERMISSION),
        module: "calculadoras",
        run: |ctx, args| Box::pin(fee(ctx, args)),
    },
    ToolSpec {
        name: "calcular_parcelas",
        title: "Simulando parcelas",
        description: "Simula o parcelamento de um valor com juros mensais, pela Tabela Price ou pelo SAC.",
        input_schema: installments_schema,
        effect: ToolEffect::Read,
        permission: Some(USE_PERMISSION),
        module: "calculadoras",
        run: |ctx, args| Box::pin(installments(ctx, args)),
    },
    ToolSpec {
        name: "calcular_verbas_rescisorias",
        title: "Calculando verbas rescisórias",
        description: "Estima as verbas rescisórias de uma dispensa sem justa causa com aviso prévio indenizado.",
        input_schema: severance_schema,
        effect: ToolEffect::Read,
        permission: Some(USE_PERMISSION),
        module: "calculadoras",
        run: |ctx, args| Box::pin(severance_pay(ctx, args)),
    },
];

fn amount(description: &str) -> Value {
    json!({ "type": "string", "description": format!("{description}, em reais, como 1.234,56") })
}

fn fee_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "base": amount("Valor-base"),
            "percent": { "type": "string", "description": "Percentual, como 20 ou 12,5" }
        },
        "required": ["base", "percent"]
    })
}

fn installments_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "principal": amount("Valor a parcelar"),
            "months": { "type": "integer", "description": "Número de parcelas mensais, de 1 a 360" },
            "rate": { "type": "string", "description": "Juros mensais em %, como 1 ou 0,5; 0 para sem juros" },
            "system": {
                "type": "string",
                "enum": ["price", "sac"],
                "description": "price (Tabela Price, padrão) ou sac (amortização constante)"
            }
        },
        "required": ["principal", "months", "rate"]
    })
}

fn severance_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "salary": amount("Último salário-base"),
            "admission": { "type": "string", "description": "Data de admissão (AAAA-MM-DD)" },
            "dismissal": { "type": "string", "description": "Data da dispensa (AAAA-MM-DD)" },
            "fgts_balance": amount("Saldo do FGTS no extrato, se informado")
        },
        "required": ["salary", "admission", "dismissal"]
    })
}

async fn require_use(ctx: &ToolContext<'_>) -> Result<(), ToolStop> {
    if FirmUser::user_has_permission(ctx.user.id, ctx.firm_id, USE_PERMISSION).await? {
        return Ok(());
    }
    Err(denied_output("Permissão calculadoras.usar necessária para usar as calculadoras.").into())
}

/// An argument as the calculator's form would send it: a missing one reads as an empty field.
fn field(args: &Value, key: &str) -> String {
    str_arg(args, key).unwrap_or_default()
}

fn brl(cents: i64) -> String {
    Money::brl(cents).format_pt_br()
}

/// A result citing the calculators' page, where the person can redo it.
fn calculated(mut result: Value) -> ToolExecutionOutput {
    result["source_ref"] = json!(SOURCE);
    result["note"] = json!(DISCLAIMER);
    let page = "/erp/juridico/calculadoras".to_string();
    let citation = ToolCitation::internal(
        SOURCE.to_string(),
        "calculadora",
        0,
        "Calculadoras Jurídicas".to_string(),
        page,
    );
    ToolExecutionOutput::cited(result, vec![citation])
}

async fn fee(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    require_use(ctx).await?;
    let base = money("base", &field(args, "base")).map_err(refusal)?;
    let rate = field(args, "percent");
    let share = percent("percent", &rate).map_err(refusal)?;
    let fee = percentage_fee(base, share).map_err(calc_error).map_err(refusal)?;
    Ok(calculated(
        json!({ "base": brl(base), "percent": rate, "fee": brl(fee) }),
    ))
}

async fn installments(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    require_use(ctx).await?;
    let wrong_system = "Escolha price (Tabela Price) ou sac.";
    let system = choice_arg(args, "system", &["price", "sac"], wrong_system)?.unwrap_or_else(|| "price".to_string());
    let method = match system.as_str() {
        "sac" => AmortizationSystem::Sac,
        _ => AmortizationSystem::Price,
    };
    let principal = money("principal", &field(args, "principal")).map_err(refusal)?;
    let rate = field(args, "rate");
    let monthly = percent("rate", &rate).map_err(refusal)?;
    let months = int_arg(args, "months")
        .and_then(|months| u32::try_from(months).ok())
        .unwrap_or(0);
    let plan = installment_plan(principal, months, monthly, method)
        .map_err(calc_error)
        .map_err(refusal)?;
    let of = |row: Option<&Installment>| row.map(|row| brl(row.instalment));
    Ok(calculated(json!({
        "principal": brl(plan.principal),
        "months": plan.months,
        "monthly_rate_percent": rate,
        "system": system,
        "first_installment": of(plan.rows.first()),
        "last_installment": of(plan.rows.last()),
        "total_paid": brl(plan.total_paid),
        "total_interest": brl(plan.total_interest),
    })))
}

async fn severance_pay(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    require_use(ctx).await?;
    let input = SeveranceInput {
        salary: money("salary", &field(args, "salary")).map_err(refusal)?,
        admission: date("admission", &field(args, "admission")).map_err(refusal)?,
        dismissal: date("dismissal", &field(args, "dismissal")).map_err(refusal)?,
        fgts_balance: optional_money("fgts_balance", &field(args, "fgts_balance")).map_err(refusal)?,
    };
    let result = severance(&input).map_err(calc_error).map_err(refusal)?;
    let items: Vec<Value> = result.items.iter().map(severance_item).collect();
    Ok(calculated(json!({
        "salary": brl(result.salary),
        "admission": result.admission,
        "dismissal": result.dismissal,
        "contract_end_with_notice": result.projected_end,
        "items": items,
        "total": brl(result.total),
        "premises": SEVERANCE_PREMISES,
    })))
}

fn severance_item(item: &SeveranceItem) -> Value {
    json!({ "item": item.key, "quantity": item.quantity, "unit": item.unit, "amount": brl(item.amount) })
}
