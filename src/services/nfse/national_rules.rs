//! What the Sistema Nacional NFS-e requires before issuing, and its wording for shared states
//! (#439, ADR 0086). Used by `SefinNacionalProvider` and by the offline fake.

use super::contract::{EmissionCheck, ProviderTexts, SettingsIssue, StateText};
use super::fee_rules::usable_iss_rate;
use super::national_fields::{is_outside_simples, is_simples, national_fields, needs_address, sends_ibscbs};
use super::settings::FirmNfseSettings;
use super::tax_rates::rates_on;
use super::tax_rules::usable_reduction_bps;
use super::tax_start::TaxStart;
use super::xml::TakerData;

/// `TSNumeroEndereco` and `TSBairro` of the official schema.
const MAX_SHORT_ADDRESS: usize = 60;

fn before_first_note(start: TaxStart) -> String {
    format!(
        "O ActaZ emite notas nacionais só para serviços a partir de {}. Emita esta nota no sistema usado até então e registre-a manualmente na fatura.",
        start.br()
    )
}

// TODO(legal): from 2027 a Simples firm sends cAtvSN and regApIBSCBSSN (NT 009, item 2.4). Release 4 of the layout,
// which carries both, had no published schema on 2026-12-23. The answer of the firm is stored already.
const SIMPLES_WAITS: &str = "O ActaZ ainda não emite notas de escritórios do Simples Nacional: o governo não publicou o layout com os campos de IBS e CBS do Simples. Emita no portal da NFS-e e registre a nota manualmente.";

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
    if !check.start.covers(check.competence_date) || !check.start.covers(check.issue_date) {
        return vec![before_first_note(check.start)];
    }
    if is_simples(check) {
        return vec![SIMPLES_WAITS.to_owned()];
    }
    if !is_outside_simples(check) {
        return vec!["Informe nas configurações de NFS-e se o escritório está no Simples Nacional.".to_owned()];
    }
    let mut issues = Vec::new();
    settings_answers(check, &mut issues);
    fee_split_answers(check, &mut issues);
    client_answers(check, &mut issues);
    address_issues(check, &mut issues);
    issues
}

fn settings_answers(check: &EmissionCheck<'_>, issues: &mut Vec<String>) {
    let settings = check.settings;
    let code = settings.national_service_code.as_deref();
    let required = [
        (
            code.is_none_or(str::is_empty),
            "Informe o código de tributação nacional (6 dígitos) nas configurações de NFS-e.",
        ),
        (
            settings.ibscbs_classification().is_none(),
            "Informe cIndOp, CST e cClassTrib de IBS/CBS nas configurações de NFS-e. Confirme com seu contador.",
        ),
        (
            settings.ibscbs_classification().is_some() && usable_reduction_bps(settings).is_none(),
            "Os códigos de IBS e CBS das configurações de NFS-e não podem ser usados. Escolha a alíquota cheia, ou a redução de 30% com a confirmação, por um administrador, dos requisitos do art. 127 da LC 214/2025.",
        ),
        (
            national_fields(check).approximate.is_none(),
            "Informe nas configurações de NFS-e os percentuais aproximados de tributos federais, estaduais e municipais, com a fonte e a data (Lei 12.741/2012). Peça os valores ao seu contador.",
        ),
    ];
    push_missing(&required, issues);
}

/// What the split of the fee needs, and withheld contributions under the old rule.
fn fee_split_answers(check: &EmissionCheck<'_>, issues: &mut Vec<String>) {
    let settings = check.settings;
    if rates_on(check.competence_date).is_none() {
        let year = check.competence_date.get(..4).unwrap_or_default();
        issues.push(format!(
            "O ActaZ ainda não tem as alíquotas de CBS e IBS de {year}, e sem elas não calcula a nota. Emita no portal da NFS-e e registre a nota manualmente."
        ));
    }
    let required = [
        (
            !check.fixed_iss && usable_iss_rate(settings).is_none(),
            "Informe na \"Configuração de ISS\" do faturamento a alíquota de ISS da prefeitura, entre 0,01% e 5,00%. Sem ela o ActaZ não separa CBS e IBS do valor combinado.",
        ),
        (
            check.withheld.csrf_cents > 0,
            "Esta fatura reteve PIS, COFINS e CSLL juntos (4,65%), pela regra antiga, e a nota só pode levar a CSLL. Emita no portal da NFS-e com os valores confirmados pelo seu contador e registre a nota manualmente.",
        ),
    ];
    push_missing(&required, issues);
}

/// An unknown answer never goes out as "not a public body": the reducer and the buyer's government depend on it.
fn client_answers(check: &EmissionCheck<'_>, issues: &mut Vec<String>) {
    let unknown = |taker: &TakerData| taker.is_company() && taker.public_body_level.is_none();
    if sends_ibscbs(check) && check.taker.is_some_and(unknown) {
        issues.push(
            "Informe nos dados do cliente se ele é um órgão público e de qual ente (regra E0903). A resposta muda o IBS e a CBS da nota."
                .to_owned(),
        );
    }
}

fn push_missing(required: &[(bool, &str)], issues: &mut Vec<String>) {
    issues.extend(
        required
            .iter()
            .filter(|(missing, _)| *missing)
            .map(|(_, text)| (*text).to_owned()),
    );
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
