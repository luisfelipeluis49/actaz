//! What São Paulo requires before a number is claimed, in pt-BR (manual v3.4.2 and city notices).

use crate::services::invoicing::round_bps;
use crate::services::nfse::contract::{EmissionCheck, PreviewLine, SettingsIssue};
use crate::services::nfse::settings::FirmNfseSettings;
use crate::services::nfse::tax_checks::FIRST_REFUSED_DATE;
use crate::services::nfse::xml::TakerData;
use crate::support::money::Money;

use super::address::CityAddress;
use super::messages::{MAX_DESCRIPTION_CHARS, MAX_NAME_CHARS, TAXED_IN_CITY};
use super::rps_key::parse_registration;
use super::text::{CityText, to_city_multiline, to_city_text};

/// Refusal 225: the rate must be between 2% and 5%.
const ISS_RATE_RANGE_BPS: std::ops::RangeInclusive<i32> = 200..=500;

const REGISTRATION_TEXT: &str = "A Inscrição Municipal (CCM) de São Paulo tem até 8 dígitos.";
const SERVICE_CODE_TEXT: &str = "O código de serviço de São Paulo tem 4 ou 5 dígitos.";
const ISS_RATE_TEXT: &str = "Em São Paulo a alíquota de ISS fica entre 2,00% e 5,00%.";
const TAXATION_TEXT: &str = "O ActaZ só emite em São Paulo serviços tributados no município. Para outra tributação, emita no portal da prefeitura e registre a nota manualmente.";

/// Refuses values that are filled in and wrong. Empty fields are allowed while the firm is still
/// setting up; `emission_issues` asks for them.
pub(super) fn settings_issues(settings: &FirmNfseSettings) -> Vec<SettingsIssue> {
    let mut issues = Vec::new();
    let mut refuse = |field, message: &str| {
        issues.push(SettingsIssue {
            field,
            message: message.to_owned(),
        });
    };
    if filled(&settings.municipal_registration).is_some_and(|raw| parse_registration(raw).is_none()) {
        refuse("municipal_registration", REGISTRATION_TEXT);
    }
    if filled(&settings.municipal_service_code).is_some_and(|code| !is_service_code(code)) {
        refuse("municipal_service_code", SERVICE_CODE_TEXT);
    }
    if settings
        .iss_rate_bps
        .is_some_and(|bps| !ISS_RATE_RANGE_BPS.contains(&bps))
    {
        refuse("iss_rate_percent", ISS_RATE_TEXT);
    }
    if filled(&settings.rps_taxation).is_some_and(|taxation| taxation != TAXED_IN_CITY) {
        refuse("rps_taxation", TAXATION_TEXT);
    }
    issues
}

pub(super) fn emission_issues(check: &EmissionCheck<'_>) -> Vec<String> {
    let mut issues: Vec<String> = settings_issues(check.settings).into_iter().map(|i| i.message).collect();
    missing_settings(check.settings, &mut issues);
    unsupported_cases(check, &mut issues);
    date_issues(check, &mut issues);
    if let Some(taker) = check.taker {
        taker_issues(taker, &mut issues);
    }
    description_issues(check.service_description, &mut issues);
    issues
}

fn missing_settings(settings: &FirmNfseSettings, issues: &mut Vec<String>) {
    let required = [
        (
            filled(&settings.municipal_registration).is_some(),
            "a Inscrição Municipal (CCM)",
        ),
        (
            filled(&settings.municipal_service_code).is_some(),
            "o código de serviço municipal",
        ),
        (filled(&settings.nbs_code).is_some(), "o código NBS"),
        (
            settings.ibscbs_classification().is_some(),
            "cIndOp, CST e cClassTrib de IBS/CBS",
        ),
        (settings.iss_rate_bps.is_some(), "a alíquota de ISS"),
        (filled(&settings.rps_taxation).is_some(), "a tributação do RPS"),
        (settings.own_pis_rate_bps.is_some(), "a alíquota de PIS do escritório"),
        (
            settings.own_cofins_rate_bps.is_some(),
            "a alíquota de COFINS do escritório",
        ),
    ];
    for (_, what) in required.iter().filter(|(present, _)| !present) {
        issues.push(format!(
            "Informe {what} nas configurações de NFS-e. A prefeitura de São Paulo exige este dado; confirme o valor com seu contador."
        ));
    }
}

fn unsupported_cases(check: &EmissionCheck<'_>, issues: &mut Vec<String>) {
    if check.settings.reg_esp_trib == "6" {
        // TODO(legal): the official documents do not say how a fixed-ISS partnership fills taxation, rate
        // and ISS in layout v2 (refusals 225 and 1614, alert 208).
        issues.push(
            "O ActaZ ainda não emite em São Paulo para sociedade de profissionais com ISS fixo, porque a regra de preenchimento não está clara no manual da prefeitura. Emita no portal da prefeitura e registre a nota manualmente."
                .to_owned(),
        );
    }
    if check.withheld.csll_cents > 0 {
        // The layout is only known for PIS, COFINS and CSLL withheld together.
        issues.push(
            "O ActaZ ainda não emite em São Paulo com retenção só de CSLL. Emita no portal da prefeitura e registre a nota manualmente."
                .to_owned(),
        );
    }
    if check.public_body_payer {
        // TODO(legal): government purchases need tpEnteGov and tpOper (refusals 240 and 642).
        issues.push(
            "O ActaZ ainda não emite em São Paulo para órgão público, porque a nota exige dados da compra governamental. Emita no portal da prefeitura e registre a nota manualmente."
                .to_owned(),
        );
    }
}

/// The city takes the RPS date as the date of the taxable event and refuses future dates (313). A stored
/// request is sent again as it was signed, so today's date does not matter for it.
fn date_issues(check: &EmissionCheck<'_>, issues: &mut Vec<String>) {
    if check.resends_stored_request {
        return;
    }
    if check.issue_date >= FIRST_REFUSED_DATE {
        // TODO(legal): IBS/CBS rules for 2027 are still open.
        issues.push(
            "O ActaZ ainda não emite em São Paulo a partir de 01/01/2027, até a revisão das regras de IBS/CBS. Emita no portal da prefeitura e registre a nota manualmente."
                .to_owned(),
        );
    }
    if check.issue_date.get(..7) != check.competence_date.get(..7) {
        // TODO(legal): which RPS date to use for a competence other than the current month.
        issues.push(
            "A prefeitura de São Paulo usa a data do RPS como data do serviço, e a competência desta fatura não é o mês atual. Emita no portal da prefeitura e registre a nota manualmente."
                .to_owned(),
        );
    }
}

fn taker_issues(taker: &TakerData, issues: &mut Vec<String>) {
    if taker.personal_use.is_none() {
        issues.push("Informe se o serviço é para uso ou consumo pessoal do cliente.".to_owned());
    }
    unsupported_text("O nome do cliente", &to_city_text(&taker.name), issues);
    if taker.document_kind != "cnpj" {
        return;
    }
    match taker.address.as_ref().map(CityAddress::from_client) {
        None => {
            issues.push("Informe o endereço do cliente. A prefeitura de São Paulo exige endereço para CNPJ.".to_owned())
        }
        Some(Err(reason)) => issues.push(reason),
        Some(Ok(_)) => {}
    }
}

fn description_issues(description: &str, issues: &mut Vec<String>) {
    let city = to_city_multiline(description);
    unsupported_text("A descrição do serviço", &city, issues);
    if city.text.chars().count() > MAX_DESCRIPTION_CHARS {
        issues.push(format!(
            "A descrição do serviço passa do limite de {MAX_DESCRIPTION_CHARS} caracteres da prefeitura."
        ));
    }
}

fn unsupported_text(what: &str, city: &CityText, issues: &mut Vec<String>) {
    if city.unsupported.is_empty() {
        return;
    }
    let list: Vec<String> = city.unsupported.iter().map(char::to_string).collect();
    issues.push(format!(
        "{what} tem caracteres que a prefeitura de São Paulo não aceita: {}. Troque-os antes de emitir.",
        list.join(" ")
    ));
}

/// Values ActaZ computes or changes before sending, shown before a human confirms.
pub(super) fn preview_lines(check: &EmissionCheck<'_>) -> Vec<PreviewLine> {
    if check.resends_stored_request {
        return vec![line(
            "Reenvio",
            "O mesmo RPS assinado antes, sem nenhuma alteração.".to_owned(),
        )];
    }
    let settings = check.settings;
    let mut lines = vec![
        line("Data do RPS e do serviço", br_date(check.issue_date)),
        line("Tributação", "Tributado em São Paulo".to_owned()),
    ];
    // TODO(legal): confirm the base of the firm's own PIS and COFINS; ActaZ applies the rate to the full fee.
    let own_taxes = [
        ("PIS do escritório", settings.own_pis_rate_bps),
        ("COFINS do escritório", settings.own_cofins_rate_bps),
    ];
    for (label, bps) in own_taxes {
        if let Some(bps) = bps {
            lines.push(line(label, tax_text(check.service_gross_cents, bps)));
        }
    }
    if let Some(taker) = check.taker {
        taker_lines(taker, &mut lines);
    }
    let sent = to_city_multiline(check.service_description).text;
    if sent != check.service_description.trim() {
        lines.push(line("Descrição como será enviada", sent));
    }
    lines
}

fn taker_lines(taker: &TakerData, lines: &mut Vec<PreviewLine>) {
    if let Some(personal) = taker.personal_use {
        let answer = if personal { "Sim" } else { "Não" };
        lines.push(line("Uso ou consumo pessoal", answer.to_owned()));
    }
    let sent: String = to_city_text(&taker.name).text.chars().take(MAX_NAME_CHARS).collect();
    if sent != taker.name.trim() {
        lines.push(line("Nome do cliente como será enviado", sent));
    }
    if taker.document_kind == "cnpj"
        && let Some(address) = &taker.address
    {
        lines.push(line("Endereço do cliente", address.one_line()));
    }
}

fn line(label: &str, value: String) -> PreviewLine {
    PreviewLine {
        label: label.to_owned(),
        value,
    }
}

fn tax_text(gross_cents: i64, bps: i32) -> String {
    let amount = Money::brl(round_bps(gross_cents, bps)).format_pt_br();
    format!("{amount} ({},{:02}%)", bps / 100, bps % 100)
}

fn br_date(iso: &str) -> String {
    iso.split('-').rev().collect::<Vec<_>>().join("/")
}

fn is_service_code(code: &str) -> bool {
    matches!(code.len(), 4 | 5) && code.bytes().all(|b| b.is_ascii_digit())
}

fn filled(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|text| !text.is_empty())
}
