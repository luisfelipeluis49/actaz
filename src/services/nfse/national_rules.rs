//! What the Sistema Nacional NFS-e requires before issuing, and its wording for shared states
//! (#439, ADR 0086). Used by `SefinNacionalProvider` and by the offline fake.

use super::contract::{EmissionCheck, ProviderTexts, SettingsIssue, StateText};
use super::settings::FirmNfseSettings;
use super::xml::is_numeric_cnpj;

pub(super) const NATIONAL_TEXTS: ProviderTexts = ProviderTexts {
    duplicate_document: "A autoridade informou que este identificador já existe. Consulte o resultado para recuperar a nota.",
    missing_issue_date: StateText {
        message: "A NFS-e foi autorizada e o XML foi salvo, mas a data de emissão (dhProc/dhEmi) está ausente ou ilegível no XML. O espelho na fatura aguarda sincronização.",
        guidance: "Baixe o XML autorizado e confira a data de emissão no portal da NFS-e. Um administrador pode informar essa data na fatura.",
    },
    missing_issue_date_on_repair: "A NFS-e foi autorizada e o XML está salvo, mas a data de emissão (dhProc/dhEmi) está ausente ou ilegível no XML. Um administrador pode informar a data conferida no portal da NFS-e.",
    identity_conflict_guidance: "Confira no portal da NFS-e qual nota usou este número. Um administrador pode encerrar esta tentativa em conflito e configurar uma série exclusiva de DPS que nenhum outro sistema utilize antes de emitir novamente.",
    conflict_closed_guidance: "Tentativa encerrada por conflito de identidade. Configure nas definições de NFS-e uma série exclusiva de DPS que nenhum outro sistema utilize antes de emitir novamente.",
    stored_note_is_ours: "A nota armazenada corresponde a esta fatura (DPS, prestador, tomador e valor coincidem). O encerramento por conflito foi recusado e a nota foi finalizada como autorizada.",
    cancellation_not_found: StateText {
        message: "O evento de cancelamento ainda não foi localizado na autoridade fiscal, o que não comprova que o cancelamento tenha falhado.",
        guidance: "Aguarde a janela de espera e consulte novamente ou verifique o portal da NFS-e. A nota permanece em 'cancelando' até confirmação ou recusa explícita.",
    },
    resend_after_change_refused: "Não é possível reenviar com o mesmo número de DPS após alterar provedor, ambiente ou CNPJ emissor.",
};

pub(super) const NATIONAL_NOT_FOUND: StateText = StateText {
    message: "A consulta não localizou a nota, o que não comprova que o envio anterior não tenha sido processado.",
    guidance: "Você pode reenviar o mesmo XML assinado (mesmo número de DPS); se a tentativa anterior tiver sido autorizada, a autoridade recusará a duplicidade e o ActaZ recuperará a nota.",
};

/// The shared settings validation already follows the national layout.
pub(super) fn national_settings_issues(_settings: &FirmNfseSettings) -> Vec<SettingsIssue> {
    Vec::new()
}

pub(super) fn national_emission_issues(check: &EmissionCheck<'_>) -> Vec<String> {
    let mut issues = Vec::new();
    check_numeric_tax_ids(check, &mut issues);
    if check
        .settings
        .national_service_code
        .as_deref()
        .is_none_or(str::is_empty)
    {
        issues.push("Informe o código de tributação nacional (6 dígitos) nas configurações de NFS-e.".to_owned());
    }
    check_non_simples_ibscbs(check, &mut issues);
    issues
}

fn check_numeric_tax_ids(check: &EmissionCheck<'_>, issues: &mut Vec<String>) {
    let firm_cnpj = check.settings.cnpj.as_deref().filter(|v| !v.is_empty());
    if firm_cnpj.is_some_and(|cnpj| !is_numeric_cnpj(cnpj)) {
        issues.push(
            "O CNPJ alfanumérico do escritório ainda não é aceito pelo schema oficial v1.01 da NFS-e (TSCNPJ exige 14 dígitos numéricos). Utilize o registro manual até a atualização do layout oficial."
                .to_owned(),
        );
    }
    if check
        .taker
        .is_some_and(|t| t.document_kind == "cnpj" && !is_numeric_cnpj(&t.document_digits))
    {
        issues.push(
            "O CNPJ alfanumérico do cliente (tomador) ainda não é aceito pelo schema oficial v1.01 da NFS-e (TSCNPJ exige 14 dígitos numéricos). Utilize o registro manual até a atualização do layout oficial."
                .to_owned(),
        );
    }
}

/// IBS/CBS rules in force for firms outside Simples Nacional (LC 214/2025, NT 007/009, Anexo I; H8).
fn check_non_simples_ibscbs(check: &EmissionCheck<'_>, issues: &mut Vec<String>) {
    if check.settings.op_simp_nac.as_deref() != Some("1") {
        return;
    }
    if check.settings.ibscbs_classification().is_none() {
        // TODO(legal): confirm mandatory vs optional IBS/CBS group for non-Simples law firms in 2026 test year (Ato Conjunto RFB/CGIBS 7/2026).
        issues.push(
            "Para escritórios fora do Simples Nacional no Emissor Nacional, informe cIndOp, CST e cClassTrib de IBS/CBS nas configurações de NFS-e (consulte seu contador; sem valor padrão automático)."
                .to_owned(),
        );
    }
    if check.public_body_payer {
        // TODO(legal): government purchases with IBS/CBS require tpEnteGov and tpOper (Anexo I E0903).
        issues.push(
            "Faturas para órgão público com IBS/CBS exigem tpEnteGov e tpOper (regra E0903), ainda não configuráveis nesta versão; utilize o registro manual."
                .to_owned(),
        );
    }
}
