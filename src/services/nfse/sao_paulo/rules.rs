//! What São Paulo requires before a number is claimed, in pt-BR (manual v3.4.2 and city notices).

use crate::services::invoicing::round_bps;
use crate::services::nfse::contract::{EmissionCheck, PreviewLine, SettingsIssue};
use crate::services::nfse::fee_split::FeeSplit;
use crate::services::nfse::national_fields::{national_split, public_body_unknown};
use crate::services::nfse::national_lines::{br_date, ibscbs_lines, line, percent};
use crate::services::nfse::settings::FirmNfseSettings;
use crate::services::nfse::tax_checks::split_issues;
use crate::services::nfse::tax_start::TaxStart;
use crate::services::nfse::xml::TakerData;
use crate::support::money::Money;

use super::address::CityAddress;
use super::fixed_iss;
use super::messages::{MAX_DESCRIPTION_CHARS, MAX_NAME_CHARS, TAXED_IN_CITY};
use super::rps_key::parse_registration;
use super::service_day;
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
    let out_of_range = |bps: i32| !ISS_RATE_RANGE_BPS.contains(&bps);
    if settings.iss_rate_bps.is_some_and(out_of_range) && !fixed_iss::has_fixed_iss(settings) {
        refuse("iss_rate_percent", ISS_RATE_TEXT);
    }
    if filled(&settings.rps_taxation).is_some_and(|taxation| taxation != TAXED_IN_CITY) {
        refuse("rps_taxation", TAXATION_TEXT);
    }
    issues
}

/// A stored request goes again as it was signed, so no rule about its contents applies to it.
pub(super) fn emission_issues(check: &EmissionCheck<'_>) -> Vec<String> {
    if check.resends_stored_request {
        return Vec::new();
    }
    // A typed day is checked against the month of the invoice below, and that month is covered here.
    let covered = |day: &str| check.start.covers(day);
    if !covered(check.competence_date) || !(check.service_date.is_some() || check.service_day().is_none_or(covered)) {
        return vec![before_first_note(check.start)];
    }
    let mut issues: Vec<String> = settings_issues(check.settings).into_iter().map(|i| i.message).collect();
    missing_settings(check.settings, &mut issues);
    issues.extend(split_issues(check, "portal da prefeitura"));
    issues.extend(fixed_iss::issue(check));
    issues.extend(service_day::issue(check));
    if let Some(taker) = check.taker {
        taker_issues(taker, &mut issues);
    }
    if public_body_unknown(check) {
        issues.push(
            "Informe nos dados do cliente se ele é um órgão público e de qual ente. A resposta muda o IBS e a CBS da nota."
                .to_owned(),
        );
    }
    description_issues(check.service_description, &mut issues);
    issues
}

fn before_first_note(start: TaxStart) -> String {
    format!(
        "O ActaZ emite em São Paulo só notas de serviços a partir de {}. Emita esta nota no portal da prefeitura e registre-a manualmente na fatura.",
        start.br()
    )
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
        (filled(&settings.rps_taxation).is_some(), "a tributação do RPS"),
    ];
    for (_, what) in required.iter().filter(|(present, _)| !present) {
        issues.push(format!(
            "Informe {what} nas configurações de NFS-e. A prefeitura de São Paulo exige este dado; confirme o valor com seu contador."
        ));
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

/// An invoice keeps the ISS rate only when the client withholds it, and never the reduction.
const TODAYS_SETTINGS: &str = "A nota usa o ISS e a redução de CBS e IBS das configurações de hoje. Confira com seu contador se eram os mesmos no mês do serviço.";

/// Values ActaZ computes or changes before sending, shown before a human confirms.
pub(super) fn preview_lines(check: &EmissionCheck<'_>) -> Vec<PreviewLine> {
    if check.resends_stored_request {
        return vec![line(
            "Reenvio",
            "O mesmo RPS assinado antes, sem nenhuma alteração.".to_owned(),
        )];
    }
    let mut lines = vec![
        line(
            "Data do RPS e do serviço",
            check
                .service_day()
                .map_or_else(|| "Falta informar o dia do serviço".to_owned(), br_date),
        ),
        line("Tributação", "Tributado em São Paulo".to_owned()),
    ];
    if check.service_date_question().is_some_and(|days| days.required) {
        lines.push(line("Mês já encerrado", TODAYS_SETTINGS.to_owned()));
    }
    if check.fixed_iss {
        fixed_iss_lines(check, &mut lines);
    }
    if let Some(split) = national_split(check) {
        iss_lines(check, &split, &mut lines);
    }
    ibscbs_lines(check, &mut lines);
    if let Some(taker) = check.taker {
        taker_lines(taker, &mut lines);
    }
    let sent = to_city_multiline(check.service_description).text;
    if sent != check.service_description.trim() {
        lines.push(line("Descrição como será enviada", sent));
    }
    lines
}

fn fixed_iss_lines(check: &EmissionCheck<'_>, lines: &mut Vec<PreviewLine>) {
    if let Some(text) = fixed_iss::sent_rate_text(check) {
        lines.push(line("ISS fixo", text));
    }
    lines.push(line(
        "Cálculo da prefeitura",
        "A prefeitura calcula o ISS, a CBS e o IBS da nota. O ISS deve ser zero, porque o escritório paga o ISS fixo em guia própria. Se a nota trouxer outro valor, o ActaZ avisa na fatura."
            .to_owned(),
    ));
}

/// The request carries the fee and the rate, never an ISS amount: the city calculates it. Its manual for 2026 applies
/// the rate to the whole fee and says that 2027 will be different, without saying how.
// TODO(legal): ActaZ keeps CBS and IBS out of the ISS base, as in the national note. A notice of the city of 2026-11-04
// put them inside it and is no longer published. With ISS withheld, the client may follow the note instead of the invoice.
fn iss_lines(check: &EmissionCheck<'_>, split: &FeeSplit, lines: &mut Vec<PreviewLine>) {
    let Some(rate) = split.iss_rate_bps else { return };
    let brl = |cents: i64| Money::brl(cents).format_pt_br();
    lines.push(line(
        "ISS pela conta do ActaZ",
        format!(
            "{} ({} sobre {})",
            brl(split.iss_cents),
            percent(rate),
            brl(split.service_cents)
        ),
    ));
    let mut text = format!(
        "O ActaZ envia o valor combinado, e a prefeitura calcula o ISS, a CBS e o IBS. Ela pode chegar a outro ISS. Se ela aplicar o ISS sobre o valor inteiro, como no manual de 2026, o ISS da nota será {}.",
        brl(round_bps(split.fee_cents, rate))
    );
    if check.withheld.iss_cents > 0 {
        text.push_str(&format!(
            " A fatura descontou {} de ISS retido; confira com seu contador se a nota trouxer outro valor.",
            brl(check.withheld.iss_cents)
        ));
    }
    lines.push(line("Cálculo da prefeitura", text));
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

fn is_service_code(code: &str) -> bool {
    matches!(code.len(), 4 | 5) && code.bytes().all(|b| b.is_ascii_digit())
}

fn filled(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|text| !text.is_empty())
}
