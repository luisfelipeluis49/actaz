//! Values the national note carries that the invoice does not show, for the human preview (#459, ADR 0086).

use crate::support::money::Money;

use super::contract::{EmissionCheck, PreviewLine};
use super::fee_split::FeeSplit;
use super::national_fields::{NationalFields, national_fields, public_body_level, sends_ibscbs};
use super::tax_rules::REDUCED;

pub(super) fn national_preview_lines(check: &EmissionCheck<'_>) -> Vec<PreviewLine> {
    if check.resends_stored_request {
        return vec![line(
            "Reenvio",
            "O mesmo pedido assinado antes, sem nenhuma alteração.".to_owned(),
        )];
    }
    let fields = national_fields(check);
    let mut lines = Vec::new();
    if sends_ibscbs(check) {
        ibscbs_lines(check, &mut lines);
    }
    tax_lines(check, &fields, &mut lines);
    if let Some(address) = &fields.taker_address {
        lines.push(line("Endereço do cliente", address.one_line()));
    }
    lines
}

fn ibscbs_lines(check: &EmissionCheck<'_>, lines: &mut Vec<PreviewLine>) {
    let Some(codes) = check.settings.ibscbs_classification() else {
        return;
    };
    let reduced = (codes.cst.as_str(), codes.c_class_trib.as_str()) == REDUCED;
    let confirmed = check.settings.tax_rules.ibscbs_reduction_confirmed_at.as_deref();
    let note = match (reduced, confirmed.and_then(|at| at.get(..10))) {
        (false, _) => String::new(),
        (true, Some(date)) => format!(" (redução de 30% confirmada em {})", br_date(date)),
        (true, None) => " (redução de 30% sem confirmação registrada)".to_owned(),
    };
    lines.push(line(
        "IBS e CBS",
        format!(
            "cIndOp {}, CST {}, cClassTrib {}{note}",
            codes.c_ind_op, codes.cst, codes.c_class_trib
        ),
    ));
    if let Some(level) = public_body_level(check) {
        lines.push(line("Cliente é órgão público", level_label(level).to_owned()));
    }
}

fn tax_lines(check: &EmissionCheck<'_>, fields: &NationalFields, lines: &mut Vec<PreviewLine>) {
    if let Some(split) = &fields.split {
        lines.push(line("ISS da nota", iss_text(check, split)));
    }
    if let Some(shares) = &fields.approximate {
        let text = format!(
            "Federais {}, estaduais {}, municipais {}{}",
            percent(shares.federal_bps),
            percent(shares.state_bps),
            percent(shares.city_bps),
            source_text(check)
        );
        lines.push(line("Tributos aproximados", text));
    }
}

/// The rate ActaZ knows, because the split depends on it. The national system applies the city's own one.
fn iss_text(check: &EmissionCheck<'_>, split: &FeeSplit) -> String {
    let brl = |cents: i64| Money::brl(cents).format_pt_br();
    let Some(rate) = split.iss_rate_bps else {
        return "ISS fixo: a nota não traz valor de ISS.".to_owned();
    };
    let mut text = format!(
        "{} ({} sobre {}). O Sistema Nacional calcula com a alíquota da prefeitura; confira se é a mesma.",
        brl(split.iss_cents),
        percent(rate),
        brl(split.service_cents)
    );
    if check.withheld.iss_cents > 0 && check.withheld.iss_cents != split.iss_cents {
        text.push_str(&format!(
            " A fatura retém {}, calculado sobre o valor combinado.",
            brl(check.withheld.iss_cents)
        ));
    }
    text
}

fn source_text(check: &EmissionCheck<'_>) -> String {
    let rules = &check.settings.tax_rules;
    match (&rules.approx_source, &rules.approx_source_date) {
        (Some(source), Some(date)) => format!(" (fonte: {source}, {})", br_date(date)),
        _ => String::new(),
    }
}

pub(super) const fn level_label(level: &str) -> &'static str {
    match level.as_bytes() {
        b"1" => "União",
        b"2" => "Estado",
        b"3" => "Distrito Federal",
        b"4" => "Município",
        _ => "Não",
    }
}

fn line(label: &str, value: String) -> PreviewLine {
    PreviewLine {
        label: label.to_owned(),
        value,
    }
}

fn percent(bps: i32) -> String {
    format!("{},{:02}%", bps / 100, bps % 100)
}

fn br_date(iso: &str) -> String {
    iso.split('-').rev().collect::<Vec<_>>().join("/")
}
