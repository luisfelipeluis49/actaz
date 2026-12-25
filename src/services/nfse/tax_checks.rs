//! Tax consistency (H6) and competence checks (H8) shared between preview and claim (#439, ADR 0086).

use crate::services::invoicing::{PublicRule, withheld_now};
use crate::support::money::Money;

use super::contract::EmissionCheck;
use super::fee_rules::usable_iss_rate;
use super::national_fields::fee_facts;
use super::preview::InvoiceForNfse;
use super::tax_rates::rates_on;
use super::tax_rules::usable_reduction_bps;
use super::tax_start::TaxStart;

/// The note has a field for each tax and its base, and a typed amount says neither. Sending it, or sending zero in its
/// place, would state a calculation that ActaZ never made. This is the only reason to give: the invoice itself cannot
/// become a note, whatever else is missing.
const TYPED_WITHHOLDING: &str = "Esta fatura tem um valor de tributos federais retidos digitado à mão, e a NFS-e emitida pelo ActaZ só leva o que ele calculou. Emita a nota no portal da prefeitura ou da NFS-e, com os valores confirmados pelo seu contador, e registre a nota manualmente.";

const UNUSABLE_CODES: &str = "Os códigos de IBS e CBS das configurações de NFS-e não podem ser usados. Escolha a alíquota cheia, ou a redução de 30% com a confirmação, por um administrador, dos requisitos do art. 127 da LC 214/2025.";
const MISSING_ISS_RATE: &str = "Informe na \"Configuração de ISS\", em Configurações fiscais, a alíquota de ISS da prefeitura, entre 0,01% e 5,00%. Sem ela o ActaZ não separa CBS e IBS do valor combinado.";

/// Checks tax consistency between `firms` (invoicing source) and `firm_nfse_settings` (H6).
pub(crate) fn collect_tax_consistency_issues(
    inv: &InvoiceForNfse,
    check: &EmissionCheck<'_>,
    issues: &mut Vec<String>,
) {
    if inv.typed_withheld_cents.is_some() {
        issues.push(TYPED_WITHHOLDING.to_owned());
        return;
    }
    let settings = check.settings;
    let firm_is_simples = inv.firm_tax_regime == "simples_nacional";
    if firm_is_simples && settings.op_simp_nac.as_deref() == Some("1") {
        issues.push(
            "Divergência tributária: o escritório está em Simples Nacional no faturamento, mas configurado como Não Optante na NFS-e."
                .to_owned(),
        );
    }
    if !firm_is_simples && settings.op_simp_nac.as_deref() == Some("3") {
        issues.push(
            "Divergência tributária: o escritório não está em Simples Nacional no faturamento, mas a NFS-e está configurada como Simples Nacional."
                .to_owned(),
        );
    }
    check_contributions(inv, check.start, issues);
    if !firm_is_simples && !check.resends_stored_request {
        check_payer_rule(inv, check, issues);
    }
    check_iss_consistency(inv, check, issues);
}

fn check_iss_consistency(inv: &InvoiceForNfse, check: &EmissionCheck<'_>, issues: &mut Vec<String>) {
    let settings = check.settings;
    if settings.op_simp_nac.as_deref() == Some("1") && inv.firm_iss_fixo != (settings.reg_esp_trib == "6") {
        issues.push(
            "Divergência de ISS fixo: alinhe a opção 'ISS fixo' da \"Configuração de ISS\" com o 'Regime especial (Sociedade de Profissionais)' da NFS-e."
                .to_owned(),
        );
    }
    if (inv.firm_iss_fixo || settings.reg_esp_trib == "6") && inv.iss_cents > 0 {
        issues.push(
            "Divergência de ISS: a fatura possui ISS retido maior que zero, incompatível com Sociedade de Profissionais (ISS fixo)."
                .to_owned(),
        );
        return;
    }
    if inv.iss_cents > 0 {
        check_retained_iss_rate_and_amount(inv, check, issues);
    }
}

/// The authority calculates ISS with the city's rate, so the invoice and the setting must agree on the rate and on the
/// amount. The invoice keeps the rate it was issued with; an invoice from before that is compared by its amount.
fn check_retained_iss_rate_and_amount(inv: &InvoiceForNfse, check: &EmissionCheck<'_>, issues: &mut Vec<String>) {
    let percent = |bps: i32| format!("{},{:02}%", bps / 100, bps % 100);
    let Some(noted) = usable_iss_rate(check.settings) else {
        issues.push(
            "A fatura possui ISS retido maior que zero, mas a alíquota de ISS não está informada na \"Configuração de ISS\", em Configurações fiscais. Informe a mesma alíquota usada na fatura."
                .to_owned(),
        );
        return;
    };
    if let Some(invoiced) = inv.iss_rate_bps.filter(|bps| *bps != noted) {
        let (invoiced, noted) = (percent(invoiced), percent(noted));
        issues.push(format!(
            "Divergência de alíquota de ISS: a fatura reteve {invoiced} e a \"Configuração de ISS\", em Configurações fiscais, usa {noted}. Confira a alíquota da prefeitura. Se for {invoiced}, corrija a configuração. Se for {noted}, cancele a fatura e emita outra."
        ));
        return;
    }
    // The rules of the provider ask for an answer that is still missing.
    let Ok(expected) = fee_facts(check).withheld_iss(inv.gross_cents) else {
        return;
    };
    if expected != inv.iss_cents {
        issues.push(format!(
            "Divergência no valor do ISS: a fatura reteve {}, mas a nota calcula {} ({} sobre o valor do serviço) com as configurações e os dados do cliente de hoje. Corrija o que mudou desde a fatura, ou cancele a fatura e emita outra.",
            Money::brl(inv.iss_cents).format_pt_br(),
            Money::brl(expected).format_pt_br(),
            percent(noted),
        ));
    }
}

/// A note must not state "nothing withheld" for contributions that ActaZ never calculated.
fn check_contributions(inv: &InvoiceForNfse, start: TaxStart, issues: &mut Vec<String>) {
    if !inv.contributions_calculated {
        issues.push(format!(
            "Esta fatura foi emitida antes de {}, sem o cálculo da retenção de PIS, COFINS e CSLL, e a nota não pode dizer que ela é zero. Emita no portal da prefeitura ou da NFS-e, com os valores confirmados pelo seu contador, e registre a nota manualmente.",
            start.br()
        ));
    }
}

/// The client's answers can change after the invoice, and the note carries the amounts of the invoice. It is refused only
/// when the amounts would be others: a small fee can have the same ones under both rules (#479).
fn check_payer_rule(inv: &InvoiceForNfse, check: &EmissionCheck<'_>, issues: &mut Vec<String>) {
    let Some(taker) = check
        .taker
        .filter(|_| inv.contributions_calculated && inv.csrf_cents == 0)
    else {
        return;
    };
    let paid_by_public_body = inv.rule().is_some_and(|rule| rule != PublicRule::FirmInSimples);
    if paid_by_public_body && taker.document_kind != "cnpj" {
        issues.push("A fatura foi emitida com a retenção de um órgão público ou de uma estatal federal, mas o cliente agora tem um CPF. Corrija o documento do cliente, ou cancele a fatura e emita outra.".to_owned());
        return;
    }
    let now = withheld_now(inv.gross_cents, inv.rule(), taker.payer_answers());
    let Some((irrf, csll)) = now.filter(|now| *now != (inv.irrf_cents, inv.csll_cents)) else {
        return;
    };
    let brl = |cents: i64| Money::brl(cents).format_pt_br();
    issues.push(format!(
        "Divergência na retenção: a fatura reteve {} de IRRF e {} de CSLL, mas quem paga, pelos dados do cliente de hoje, retém {} e {} (IN RFB 2.356/2026). Se os dados estiverem certos, cancele a fatura e emita outra. Se não, corrija os dados do cliente.",
        brl(inv.irrf_cents),
        brl(inv.csll_cents),
        brl(irrf),
        brl(csll),
    ));
}

/// What every authority needs before a fee can be split, and contributions withheld under the old rule. `portal` is
/// where the person issues the note instead.
pub(super) fn split_issues(check: &EmissionCheck<'_>, portal: &str) -> Vec<String> {
    let settings = check.settings;
    let mut issues = Vec::new();
    if settings.ibscbs_classification().is_some() && usable_reduction_bps(settings).is_none() {
        issues.push(UNUSABLE_CODES.to_owned());
    }
    if rates_on(check.competence_date).is_none() {
        let year = check.competence_date.get(..4).unwrap_or_default();
        issues.push(format!(
            "O ActaZ ainda não tem as alíquotas de CBS e IBS de {year}, e sem elas não calcula a nota. Emita no {portal} e registre a nota manualmente."
        ));
    }
    if !check.fixed_iss && usable_iss_rate(settings).is_none() {
        issues.push(MISSING_ISS_RATE.to_owned());
    }
    if check.withheld.csrf_cents > 0 {
        issues.push(format!(
            "Esta fatura reteve PIS, COFINS e CSLL juntos (4,65%), pela regra antiga, e a nota só pode levar a CSLL. Emita no {portal} com os valores confirmados pelo seu contador e registre a nota manualmente."
        ));
    }
    issues
}

/// Refuses an invoice without a readable competence, for every provider.
pub(crate) fn collect_competence_issues(inv: &InvoiceForNfse, issues: &mut Vec<String>) {
    if inv.competence_month.get(..10).is_none() {
        issues.push("A data de competência da fatura é inválida para emissão de NFS-e.".to_owned());
    }
}
