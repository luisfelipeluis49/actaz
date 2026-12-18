//! Fee assessment for CRM rules 11–13. All amounts are BRL cents.
use serde::{Deserialize, Serialize};

/// Bounds keep even rate × quantity exact in the browser's JSON number representation.
pub const MAX_CENTS: i64 = 1_000_000_000_000;
pub const MAX_UNITS: u16 = 1_200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, laravel::prelude::Enum)]
#[serde(rename_all = "snake_case")]
pub enum FeeMode {
    Fixo,
    PercentualSobreValorCausa,
    Exito,
    PorHora,
    MensalPartido,
    Hibrido,
}

#[derive(Debug, Default, Clone, Deserialize, Serialize, laravel::validation::Validate)]
#[serde(default, deny_unknown_fields)]
pub struct FeeInput {
    pub mode: Option<FeeMode>,
    pub fixed_cents: Option<i64>,
    pub claim_cents: Option<i64>,
    pub benefit_cents: Option<i64>,
    pub sucumbencia_cents: Option<i64>,
    pub percentage_bps: Option<u16>,
    pub units: Option<u16>,
    pub success_in_money: Option<bool>,
    pub family_without_economic_content: bool,
    pub pro_bono: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Severity {
    Block,
    Warn,
}

#[derive(Debug, Serialize)]
pub struct Finding {
    pub severity: Severity,
    pub code: &'static str,
    pub message: &'static str,
    pub citation: &'static str,
}

#[derive(Debug, Default, Serialize)]
pub struct Assessment {
    pub contractual_cents: Option<i64>,
    pub success_cents: Option<i64>,
    pub combined_cents: Option<i64>,
    pub minimum_cents: Option<i64>,
    pub findings: Vec<Finding>,
}

impl Assessment {
    pub fn block(&mut self, code: &'static str, message: &'static str, citation: &'static str) {
        self.findings.push(Finding {
            severity: Severity::Block,
            code,
            message,
            citation,
        });
    }

    pub fn warn(&mut self, code: &'static str, message: &'static str, citation: &'static str) {
        self.findings.push(Finding {
            severity: Severity::Warn,
            code,
            message,
            citation,
        });
    }

    pub fn blocked(&self) -> bool {
        self.findings.iter().any(|finding| finding.severity == Severity::Block)
    }
}

/// Round a nonnegative percentage to the nearest cent, with exact half cents rounded up.
fn percentage(cents: i64, bps: u16) -> i64 {
    (cents * i64::from(bps) + 5_000) / 10_000
}

pub fn assess(input: &FeeInput, practice_area: &str, minimum: Option<i64>) -> Assessment {
    let mut result = Assessment {
        minimum_cents: minimum,
        ..Assessment::default()
    };
    let Some(mode) = input.mode else {
        result.block(
            "fee_mode",
            "Selecione a modalidade de honorários.",
            "CED, art. 48, § 1º",
        );
        return result;
    };
    let bps = input.percentage_bps.filter(|bps| (1..=10_000).contains(bps));
    let has_success = matches!(mode, FeeMode::Exito | FeeMode::Hibrido);

    if has_success {
        assess_success(input, mode, practice_area, bps, &mut result);
    }

    let Some(contractual) = contractual_cents(input, mode, bps, result.success_cents) else {
        result.block(
            "fee_values",
            "Preencha os valores exigidos para a modalidade de honorários.",
            "CED, art. 48, § 1º",
        );
        return result;
    };
    result.contractual_cents = Some(contractual);

    assess_pro_bono(input, mode, contractual, has_success, &mut result);
    assess_minimum(input, contractual, minimum, &mut result);
    assess_quota_litis(input, contractual, has_success, &mut result);
    result
}

/// The contractual fee for the mode, or `None` when its required values are missing or out of range.
fn contractual_cents(input: &FeeInput, mode: FeeMode, bps: Option<u16>, success_cents: Option<i64>) -> Option<i64> {
    use FeeMode::*;
    let fixed = input.fixed_cents.filter(|cents| (0..=MAX_CENTS).contains(cents));
    let units = input.units.filter(|units| (1..=MAX_UNITS).contains(units));
    match mode {
        Fixo => fixed,
        PercentualSobreValorCausa => input
            .claim_cents
            .filter(|cents| (1..=MAX_CENTS).contains(cents))
            .zip(bps)
            .map(|(claim, bps)| percentage(claim, bps)),
        Exito => success_cents,
        PorHora | MensalPartido => fixed.zip(units).map(|(rate, units)| rate * i64::from(units)),
        Hibrido => fixed
            .filter(|cents| *cents > 0)
            .zip(success_cents)
            .map(|(fixed, success)| fixed + success),
    }
}

fn assess_pro_bono(input: &FeeInput, mode: FeeMode, contractual: i64, has_success: bool, result: &mut Assessment) {
    if input.pro_bono {
        if mode != FeeMode::Fixo || contractual != 0 {
            result.block(
                "pro_bono_paid",
                "A atuação pro bono exige honorários fixos de valor zero.",
                "CED, art. 30, § 1º",
            );
        } else {
            result.warn(
                "pro_bono",
                "Confirme a prestação gratuita, eventual e voluntária e o enquadramento do beneficiário.",
                "CED, art. 30, § 1º",
            );
        }
    } else if contractual == 0 && !has_success {
        result.block(
            "fee_zero",
            "Informe honorários positivos ou indique atuação pro bono.",
            "CED, arts. 30 e 48",
        );
    }
}

fn assess_minimum(input: &FeeInput, contractual: i64, minimum: Option<i64>, result: &mut Assessment) {
    if minimum.is_some_and(|minimum| contractual < minimum) && !input.pro_bono {
        result.warn(
            "below_minimum",
            "Honorários abaixo do mínimo seccional. Confirme a análise de aviltamento.",
            "CED, art. 48, § 6º; EOAB, art. 58, V",
        );
    }
}

/// Contractual fees plus the estimated sucumbência may not exceed half of the estimated economic benefit.
fn assess_quota_litis(input: &FeeInput, contractual: i64, has_success: bool, result: &mut Assessment) {
    if !has_success {
        return;
    }
    let (Some(benefit), Some(sucumbencia)) = (
        input.benefit_cents,
        input.sucumbencia_cents.filter(|cents| (0..=MAX_CENTS).contains(cents)),
    ) else {
        return;
    };
    let combined = contractual + sucumbencia;
    result.combined_cents = Some(combined);
    if combined * 2 > benefit {
        result.block(
            "quota_litis_limit",
            "Honorários contratuais e sucumbência estimada excedem 50% do benefício econômico estimado.",
            "CED, art. 50",
        );
    }
}

fn assess_success(input: &FeeInput, mode: FeeMode, practice_area: &str, bps: Option<u16>, result: &mut Assessment) {
    if input.success_in_money != Some(true) {
        result.block(
            "success_in_money",
            "Confirme o pagamento dos honorários de êxito em dinheiro.",
            "CED, art. 50",
        );
    }
    let non_economic = mode == FeeMode::Exito
        && (practice_area == "criminal" || (practice_area == "familia" && input.family_without_economic_content));
    let minimum_benefit = i64::from(!non_economic);
    result.success_cents = input
        .benefit_cents
        .filter(|cents| (minimum_benefit..=MAX_CENTS).contains(cents))
        .zip(bps)
        .map(|(benefit, bps)| percentage(benefit, bps));
    if !input
        .sucumbencia_cents
        .is_some_and(|cents| (0..=MAX_CENTS).contains(&cents))
    {
        result.block(
            "sucumbencia_estimate",
            "Informe a sucumbência estimada em reais, inclusive se for zero.",
            "CED, art. 50",
        );
    }
    warn_success_moderation(practice_area, bps, non_economic, result);
}

fn warn_success_moderation(practice_area: &str, bps: Option<u16>, non_economic: bool, result: &mut Assessment) {
    if bps.is_some_and(|bps| bps > 3000) {
        result.warn(
            "success_moderation",
            "O percentual de êxito supera 30%. Confirme a moderação dos honorários.",
            "CED, art. 49",
        );
    }
    if matches!(practice_area, "previdenciario" | "trabalhista") && bps.is_some_and(|bps| bps > 2000) {
        result.warn(
            "practice_moderation",
            "Revise a moderação dos honorários de êxito nesta área. A faixa usual de moderação é de 20% a 30%.",
            "CED, arts. 48–50; EOAB, art. 22",
        );
    }
    if non_economic {
        result.warn(
            "pure_success_ethics",
            "Atenção ética: prefira honorários fixos ou por etapa a êxito puro nesta matéria.",
            "CED, arts. 48–50; EOAB, art. 22",
        );
    }
}
