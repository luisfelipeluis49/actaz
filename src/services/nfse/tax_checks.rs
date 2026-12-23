//! Tax consistency (H6) and competence checks (H8) shared between preview and claim (#439, ADR 0086).

use crate::services::invoicing::round_bps;
use crate::support::money::Money;

use super::preview::InvoiceForNfse;
use super::settings::FirmNfseSettings;

/// First date São Paulo still refuses, until its own IBS/CBS rules for 2027 are done. The national rules decide per
/// regime (`national_rules`).
pub(super) const FIRST_REFUSED_DATE: &str = "2027-01-01";

/// Checks tax consistency between `firms` (invoicing source) and `firm_nfse_settings` (H6).
pub(crate) fn collect_tax_consistency_issues(
    inv: &InvoiceForNfse,
    settings: &FirmNfseSettings,
    issues: &mut Vec<String>,
) {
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
    check_iss_consistency(inv, settings, issues);
}

fn check_iss_consistency(inv: &InvoiceForNfse, settings: &FirmNfseSettings, issues: &mut Vec<String>) {
    if settings.op_simp_nac.as_deref() == Some("1") && inv.firm_iss_fixo != (settings.reg_esp_trib == "6") {
        issues.push(
            "Divergência de ISS fixo: alinhe a opção 'ISS fixo' do faturamento com o 'Regime especial (Sociedade de Profissionais)' da NFS-e."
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
        check_retained_iss_rate_and_amount(inv, settings, issues);
    }
}

fn check_retained_iss_rate_and_amount(inv: &InvoiceForNfse, settings: &FirmNfseSettings, issues: &mut Vec<String>) {
    let Some(nfse_bps) = settings.iss_rate_bps.filter(|&bps| bps > 0) else {
        issues.push(
            "A fatura possui ISS retido maior que zero, mas a alíquota de ISS não está informada nas configurações de NFS-e. Informe a mesma alíquota usada na fatura."
                .to_owned(),
        );
        return;
    };
    if let Some(difference) = other_iss_rate(inv, nfse_bps) {
        issues.push(difference);
        return;
    }
    let expected_iss = round_bps(inv.gross_cents, nfse_bps);
    if expected_iss != inv.iss_cents {
        let diff = (inv.iss_cents - expected_iss).abs();
        issues.push(format!(
            "Divergência no valor do ISS: a fatura registra {} de ISS retido, mas a alíquota configurada na NFS-e ({},{:02}%) sobre os honorários resulta em {} (diferença de {}). Ajuste a alíquota de ISS para corresponder à fatura emitida antes de transmitir.",
            Money::brl(inv.iss_cents).format_pt_br(),
            nfse_bps / 100,
            nfse_bps % 100,
            Money::brl(expected_iss).format_pt_br(),
            Money::brl(diff).format_pt_br(),
        ));
    }
}

/// The authority calculates the note with the city's rate, so the invoice and the settings must agree on it. The
/// invoice keeps the rate it was issued with: a later change of the firm's rate does not matter. Only an invoice from
/// before that rate was kept is compared with the current one.
fn other_iss_rate(inv: &InvoiceForNfse, nfse_bps: i32) -> Option<String> {
    let percent = |bps: i32| format!("{},{:02}%", bps / 100, bps % 100);
    let invoice_bps = inv.iss_rate_bps.unwrap_or(inv.firm_iss_retention_bps);
    if invoice_bps == nfse_bps {
        return None;
    }
    let (invoiced, noted) = (percent(invoice_bps), percent(nfse_bps));
    Some(match inv.iss_rate_bps {
        Some(_) => format!(
            "Divergência de alíquota de ISS: a fatura reteve {invoiced} e as configurações de NFS-e usam {noted}. Confira a alíquota da prefeitura. Se for {invoiced}, corrija as configurações de NFS-e. Se for {noted}, cancele a fatura, corrija a \"Configuração de ISS\" do faturamento e emita outra."
        ),
        None => format!(
            "Divergência de alíquota de ISS: a \"Configuração de ISS\" do faturamento usa {invoiced} e as configurações de NFS-e usam {noted}. Deixe as duas com a alíquota da prefeitura."
        ),
    })
}

/// Refuses an invoice without a readable competence, for every provider.
pub(crate) fn collect_competence_issues(inv: &InvoiceForNfse, issues: &mut Vec<String>) {
    if inv.competence_month.get(..10).is_none() {
        issues.push("A data de competência da fatura é inválida para emissão de NFS-e.".to_owned());
    }
}
