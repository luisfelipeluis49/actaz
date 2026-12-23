//! What the Sistema Nacional NFS-e requires before issuing, and its wording for shared states
//! (#439, ADR 0086). Used by `SefinNacionalProvider` and by the offline fake.

use super::contract::{EmissionCheck, ProviderTexts, SettingsIssue, StateText};
use super::national_fields::{
    FIRST_2027_DATE, FIRST_IBSCBS_DATE, is_outside_simples, is_simples, national_fields, needs_address, sends_ibscbs,
};
use super::national_lines::br_month;
use super::own_taxes::OwnTaxBase;
use super::settings::FirmNfseSettings;

/// `TSNumeroEndereco` and `TSBairro` of the official schema.
const MAX_SHORT_ADDRESS: usize = 60;

const FIXED_ISS_IN_SIMPLES: &str = "Escritório de advocacia no Simples Nacional não recolhe ISS fixo (LC 123/2006, art. 18, § 22-A). Selecione 'Nenhum' no regime especial das configurações de NFS-e.";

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

/// A stored request goes again as it was signed, so no rule about its contents applies to it.
pub(super) fn national_emission_issues(check: &EmissionCheck<'_>) -> Vec<String> {
    if check.resends_stored_request {
        return Vec::new();
    }
    let mut issues = Vec::new();
    if check
        .settings
        .national_service_code
        .as_deref()
        .is_none_or(str::is_empty)
    {
        issues.push("Informe o código de tributação nacional (6 dígitos) nas configurações de NFS-e.".to_owned());
    }
    if is_simples(check) {
        simples_issues(check, &mut issues);
    } else if is_outside_simples(check) {
        outside_simples_issues(check, &mut issues);
    } else {
        issues.push("Informe nas configurações de NFS-e se o escritório está no Simples Nacional.".to_owned());
    }
    address_issues(check, &mut issues);
    issues
}

fn simples_issues(check: &EmissionCheck<'_>, issues: &mut Vec<String>) {
    let (settings, withheld) = (check.settings, check.withheld);
    let mut refuse = |refused: bool, message: &str| {
        if refused {
            issues.push(message.to_owned());
        }
    };
    let regime = settings.reg_ap_trib_sn.as_deref();
    refuse(
        regime.is_none(),
        "Informe nas configurações de NFS-e o regime de apuração do Simples Nacional (regra E0166). Confirme com seu contador.",
    );
    refuse(settings.reg_esp_trib != "0", FIXED_ISS_IN_SIMPLES);
    // E0635 and E0640: with ISS outside the DAS the rate goes in the note only where the city has no active agreement,
    // and ActaZ never sends it.
    refuse(
        matches!(regime, Some("2" | "3")) && settings.municipality_convenio != "emissor_nacional",
        "Com o ISS recolhido fora do Simples Nacional, a nota só dispensa a alíquota de ISS se o município tiver convênio ativo com o Sistema Nacional. Confirme o convênio nas configurações de NFS-e ou emita no portal e registre a nota manualmente.",
    );
    refuse(
        withheld.iss_cents > 0 || withheld.irrf_cents > 0 || withheld.csrf_cents > 0,
        "Esta fatura tem impostos retidos na fonte, mas o escritório está configurado no Simples Nacional. Confira o regime da época da fatura com seu contador e registre a nota manualmente.",
    );
    if check.competence_date >= FIRST_2027_DATE {
        simples_2027_issues(settings, issues);
    }
    if national_fields(check).approximate.is_none() {
        let month = check.competence_date.get(..7).unwrap_or_default();
        issues.push(format!(
            "Informe nas configurações de NFS-e a alíquota efetiva do Simples Nacional válida para {} (Lei 12.741/2012). Peça o valor ao seu contador.",
            br_month(month)
        ));
    }
}

fn simples_2027_issues(settings: &FirmNfseSettings, issues: &mut Vec<String>) {
    // TODO(legal): from 2027 a Simples firm sends cAtvSN = 14 and regApIBSCBSSN (NT 009, item 2.4). Release 4 of the
    // layout, which carries both, had no published schema on 2026-12-23.
    issues.push(
        "O layout oficial publicado ainda não tem os campos de IBS e CBS do Simples Nacional, obrigatórios a partir de 01/01/2027. Emita no portal da NFS-e e registre a nota manualmente."
            .to_owned(),
    );
    if settings.tax_rules.reg_ap_ibscbs_sn.is_none() {
        issues.push(
            "Informe nas configurações de NFS-e como o escritório recolhe IBS e CBS a partir de 2027. Confirme com seu contador."
                .to_owned(),
        );
    }
}

fn outside_simples_issues(check: &EmissionCheck<'_>, issues: &mut Vec<String>) {
    let (settings, fields) = (check.settings, national_fields(check));
    // The layout adds CBS and IBS to the note's total "from 2027" and does not say if the competence or the issue date
    // decides, so both must be in 2026.
    if check.competence_date >= FIRST_2027_DATE || check.issue_date >= FIRST_2027_DATE {
        // TODO(legal): the owner must decide if a fee from 2027 is agreed with or without CBS and IBS.
        issues.push(
            "A partir de 01/01/2027, CBS e IBS são somados ao preço na nota de quem está fora do Simples Nacional, e o ActaZ ainda não trata essa diferença na fatura. Emita no portal da NFS-e e registre a nota manualmente."
                .to_owned(),
        );
    }
    if check.competence_date >= FIRST_IBSCBS_DATE && settings.ibscbs_classification().is_none() {
        issues.push(
            "Para escritórios fora do Simples Nacional no Emissor Nacional, informe cIndOp, CST e cClassTrib de IBS/CBS nas configurações de NFS-e (consulte seu contador; sem valor padrão automático)."
                .to_owned(),
        );
    }
    if check.competence_date < FIRST_2027_DATE && fields.own_taxes.is_none() {
        own_tax_issues(settings, issues);
    }
    if fields.approximate.is_none() {
        issues.push(
            "Informe nas configurações de NFS-e os percentuais aproximados de tributos federais, estaduais e municipais, com a fonte e a data (Lei 12.741/2012). Peça os valores ao seu contador."
                .to_owned(),
        );
    }
    let level_unknown = check.taker.is_some_and(|taker| taker.public_body_level.is_none());
    if check.public_body_payer && level_unknown && sends_ibscbs(check) {
        issues.push(
            "A fatura está marcada como de órgão público. Informe nos dados do cliente se ele é um órgão público e de qual ente (regra E0903)."
                .to_owned(),
        );
    }
}

fn own_tax_issues(settings: &FirmNfseSettings, issues: &mut Vec<String>) {
    let missing = |bps: Option<i32>| bps.is_none_or(|bps| bps <= 0);
    let required = [
        (missing(settings.own_pis_rate_bps), "a alíquota de PIS do escritório"),
        (
            missing(settings.own_cofins_rate_bps),
            "a alíquota de COFINS do escritório",
        ),
        (
            settings.tax_rules.own_tax_base.is_none(),
            "a base de cálculo de PIS e COFINS do escritório",
        ),
        (
            settings.tax_rules.own_tax_base == Some(OwnTaxBase::Tema118) && missing(settings.iss_rate_bps),
            "a alíquota de ISS, que o Tema 118 desconta da base de PIS e COFINS,",
        ),
    ];
    for (_, what) in required.iter().filter(|(missing, _)| *missing) {
        issues.push(format!(
            "Informe {what} nas configurações de NFS-e. Confirme com seu contador."
        ));
    }
}

fn address_issues(check: &EmissionCheck<'_>, issues: &mut Vec<String>) {
    let Some(taker) = check.taker.filter(|_| needs_address(check)) else {
        return;
    };
    let Some(address) = &taker.address else {
        issues.push(
            "Informe o endereço do cliente. O Sistema Nacional exige endereço quando há ISS retido ou quando o IBS e a CBS são devidos no local do cliente (regras E0239, E0241 e E0243)."
                .to_owned(),
        );
        return;
    };
    let limits = [(&address.number, "O número"), (&address.district, "O bairro")];
    for (_, what) in limits
        .iter()
        .filter(|(value, _)| value.chars().count() > MAX_SHORT_ADDRESS)
    {
        issues.push(format!(
            "{what} do endereço do cliente passa de {MAX_SHORT_ADDRESS} caracteres, o limite do Sistema Nacional."
        ));
    }
}
