//! A partnership of professionals with a fixed ISS (#459, ADR 0086).
//!
//! It is taxed in São Paulo like every other firm of the city, and its ISS is paid by a guide of its own (taxpayer
//! manual v6.4, item 3.5). The layout still asks for a rate, and no document says which one.

use roxmltree::Document;

use crate::services::nfse::contract::EmissionCheck;
use crate::services::nfse::fixed_iss::{FixedIssForm, FixedIssLesson, LotAnswer, NoForm, form_to_send};
use crate::services::nfse::settings::FirmNfseSettings;

use super::note::party_document;
use super::refusals::{OWN_RATE_USED, RATE_REFUSED};
use super::replies::{child_text, children};
use super::rps_key::parse_registration;

/// `regEspTrib` of a partnership of professionals.
const PARTNERSHIP: &str = "6";

const NEEDS_TEST: &str = "O escritório paga ISS fixo, e o manual da prefeitura não diz qual alíquota a nota deve levar. Antes da primeira nota real, faça um teste em Homologação: o ActaZ guarda a forma que a prefeitura aceitar. Uma resposta com o alerta 208 não conta, porque nela a prefeitura usa outra alíquota.";
const CHOOSE_FORM: &str =
    "A prefeitura recusou a alíquota 0,00 para o ISS fixo (código 225). Escolha na prévia a forma do próximo teste.";
const ZERO_FIRST: &str =
    "Teste primeiro a alíquota 0,00. A forma com 0,05 só pode ser usada depois que a prefeitura recusar a primeira.";

pub(super) fn has_fixed_iss(settings: &FirmNfseSettings) -> bool {
    settings.reg_esp_trib == PARTNERSHIP
}

pub(super) fn issue(check: &EmissionCheck<'_>) -> Option<String> {
    let reason = match form_to_send(check).err().filter(|_| check.fixed_iss)? {
        NoForm::NeedsTest => NEEDS_TEST,
        NoForm::ChooseForm => CHOOSE_FORM,
        NoForm::ZeroFirst => ZERO_FIRST,
    };
    Some(reason.to_owned())
}

/// For the preview.
pub(super) fn sent_rate_text(check: &EmissionCheck<'_>) -> Option<String> {
    let rate = match form_to_send(check).ok()? {
        FixedIssForm::Zero => "0,00",
        FixedIssForm::Five => "0,05",
    };
    let origin = if check.settings.fixed_iss.fixed_iss_form.is_some() {
        "a forma que a prefeitura aceitou em um teste"
    } else {
        "ainda não confirmada: este teste mostra se a prefeitura aceita"
    };
    Some(format!("Alíquota enviada: {rate} ({origin})."))
}

pub(super) fn lesson(signed_lot: &str, settings: &FirmNfseSettings, answer: &LotAnswer) -> Option<FixedIssLesson> {
    let form = requested_form(signed_lot, settings)?;
    match answer {
        // With this alert the city did not use the form, so nobody knows which ISS a real note would have.
        LotAnswer::Validated { alerts } if alerts.iter().any(|code| code == OWN_RATE_USED) => None,
        LotAnswer::Validated { .. } => Some(FixedIssLesson::Accepted(form)),
        LotAnswer::Refused(code) => (code == RATE_REFUSED).then_some(FixedIssLesson::Refused(form)),
    }
}

/// The form in our own signed lot, when it is one of the firm as the settings describe it now.
fn requested_form(signed_lot: &str, settings: &FirmNfseSettings) -> Option<FixedIssForm> {
    if !has_fixed_iss(settings) {
        return None;
    }
    let doc = Document::parse(signed_lot).ok()?;
    let sender = party_document(children(doc.root_element(), "Cabecalho").next()?, "CPFCNPJRemetente")?;
    let rps = children(doc.root_element(), "RPS").next()?;
    let key = children(rps, "ChaveRPS").next()?;
    let registration = parse_registration(child_text(key, "InscricaoPrestador")?)?;
    let same_firm = settings.cnpj.as_deref() == Some(sender)
        && settings.municipal_registration.as_deref().and_then(parse_registration) == Some(registration)
        && settings.municipal_service_code.as_deref() == child_text(rps, "CodigoServico");
    if !same_firm || child_text(rps, "ISSRetido") != Some("false") {
        return None;
    }
    match child_text(rps, "AliquotaServicos")? {
        "0.00" => Some(FixedIssForm::Zero),
        "0.05" => Some(FixedIssForm::Five),
        _ => None,
    }
}
