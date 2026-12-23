//! Tax consistency (H6) and IBS/CBS regulatory checks (H8) shared between preview and claim (#439, ADR 0086).

use crate::services::invoicing::round_bps;
use crate::support::money::Money;

use super::preview::InvoiceForNfse;
use super::routing::NfseProviderKind;
use super::settings::FirmNfseSettings;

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
    if nfse_bps != inv.firm_iss_retention_bps {
        issues.push(format!(
            "Divergência de alíquota de ISS: o faturamento usa {},{:02}% e a NFS-e usa {},{:02}%. Alinhe ambas antes de emitir.",
            inv.firm_iss_retention_bps / 100,
            inv.firm_iss_retention_bps % 100,
            nfse_bps / 100,
            nfse_bps % 100
        ));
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

/// Validates IBS/CBS rules in force (LC 214/2025, NT 007/009, Anexo I; H8).
/// Refuses open legal cases cleanly with `TODO(legal)` rather than guessing defaults.
pub(crate) fn collect_ibscbs_issues(
    inv: &InvoiceForNfse,
    settings: &FirmNfseSettings,
    provider: Option<NfseProviderKind>,
    issues: &mut Vec<String>,
) {
    let Some(comp_date) = inv.competence_month.get(..10) else {
        issues.push("A data de competência da fatura é inválida para emissão de NFS-e.".to_owned());
        return;
    };
    if comp_date >= "2027-01-01" {
        // TODO(legal): confirm mandatory IBS/CBS v1.02 cutover and Simples Nacional 2027 rules before enabling 2027+ competences.
        issues.push(
            "Competências a partir de 01/01/2027 exigem revisão das regras obrigatórias de IBS/CBS (layout v1.02); utilize o registro manual até a atualização."
                .to_owned(),
        );
        return;
    }
    if provider == Some(NfseProviderKind::SefinNacional) && settings.op_simp_nac.as_deref() == Some("1") {
        if settings.ibscbs_classification().is_none() {
            // TODO(legal): confirm mandatory vs optional IBS/CBS group for non-Simples law firms in 2026 test year (Ato Conjunto RFB/CGIBS 7/2026).
            issues.push(
                "Para escritórios fora do Simples Nacional no Emissor Nacional, informe cIndOp, CST e cClassTrib de IBS/CBS nas configurações de NFS-e (consulte seu contador; sem valor padrão automático)."
                    .to_owned(),
            );
        }
        if inv.public_body_payer {
            // TODO(legal): government purchases with IBS/CBS require tpEnteGov and tpOper (Anexo I E0903).
            issues.push(
                "Faturas para órgão público com IBS/CBS exigem tpEnteGov e tpOper (regra E0903), ainda não configuráveis nesta versão; utilize o registro manual."
                    .to_owned(),
            );
        }
    }
}
