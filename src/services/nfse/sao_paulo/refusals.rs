//! Codes with which the city refuses a request, and their explanation in Portuguese.
//!
//! Each code was read in the manual v3.4.2, pp. 86-94. Only a code listed here means that nothing was
//! created. 215, 216, 217, 218, 338, 372, 373 and 1110 speak of an RPS that already became a note or of a
//! request that was not processed, so they stay out, like every code that is not listed.

use crate::services::nfse::errors::PlainRejection;

/// The rate must be between 2% and 5%.
pub(super) const RATE_REFUSED: &str = "225";

/// Alert: the city uses its own rate instead of the one that was sent.
pub(super) const OWN_RATE_USED: &str = "208";

/// Message and certificate problems, common to every operation.
const MESSAGE_REFUSALS: &[&str] = &[
    "1001", "1002", "1050", "1051", "1052", "1053", "1054", "1055", "1056", "1057", "1100", "1101", "1102", "1107",
    "1109",
];

const ISSUE_REFUSALS: &[&str] = &[
    "104", "106", "107", "108", "206", "207", "209", "219", "220", "222", "225", "240", "246", "251", "252", "253",
    "260", "261", "268", "272", "273", "277", "283", "284", "286", "287", "288", "289", "290", "291", "292", "293",
    "294", "295", "297", "298", "301", "302", "303", "304", "305", "306", "310", "311", "312", "313", "314", "315",
    "317", "318", "320", "321", "322", "335", "342", "343", "361", "367", "394", "619", "628", "630", "631", "632",
    "633", "634", "635", "636", "637", "638", "639", "640", "641", "642", "644", "645", "646", "660", "1108", "1201",
    "1202", "1203", "1206", "1207", "1208", "1223", "1614", "1647",
];

/// 1304 ("error while cancelling") says nothing about the note, so it stays unclear.
const CANCELLATION_REFUSALS: &[&str] = &["323", "324", "386", "1303", "1305", "1306", "1404"];

pub fn is_issue_refusal(code: &str) -> bool {
    MESSAGE_REFUSALS.contains(&code) || ISSUE_REFUSALS.contains(&code)
}

pub fn is_cancellation_refusal(code: &str) -> bool {
    MESSAGE_REFUSALS.contains(&code) || CANCELLATION_REFUSALS.contains(&code)
}

pub(super) fn explain(code: &str, raw_message: &str) -> PlainRejection {
    let raw = raw_message.trim();
    let message = if raw.is_empty() {
        "A prefeitura de São Paulo recusou o pedido."
    } else {
        raw
    };
    PlainRejection {
        code: code.trim().to_owned(),
        message: message.to_owned(),
        guidance: guidance_for(code.trim()).to_owned(),
    }
}

fn guidance_for(code: &str) -> &'static str {
    match code {
        "1050" | "1051" | "1052" | "1053" | "1054" | "1055" | "1100" | "1107" => {
            "Confira se o e-CNPJ A1 ativo é do escritório, está na validade e não foi revogado."
        }
        "1202" | "1207" | "1208" | "1404" => {
            "Confira a Inscrição Municipal (CCM) nas configurações de NFS-e e a autorização do escritório para emitir pelo Web Service no portal da prefeitura."
        }
        "222" | "306" | "310" | "335" | "361" | "367" => {
            "Confira com seu contador o código de serviço municipal cadastrado para o CCM do escritório."
        }
        RATE_REFUSED => {
            "Confira com seu contador a alíquota de ISS nas configurações. Se o escritório paga ISS fixo e está em Homologação, abra a prévia de novo e escolha a outra forma de enviar a alíquota."
        }
        "206" | "321" | "1614" => {
            "Confira com seu contador a tributação e a alíquota de ISS nas configurações de NFS-e."
        }
        "209" | "311" => "Confira com seu contador se este cliente pode reter o ISS desta fatura.",
        "268" | "273" | "277" | "286" | "294" | "628" | "630" | "660" => {
            "Confira com seu contador os códigos NBS, cIndOp e cClassTrib nas configurações de NFS-e."
        }
        "219" | "220" | "246" | "251" | "252" | "253" | "260" | "302" | "317" | "318" | "320" | "342" | "633"
        | "636" | "1108" | "1109" => "Confira o CPF ou CNPJ e o endereço do cliente antes de emitir de novo.",
        "240" | "283" | "295" | "297" | "298" | "619" | "634" | "635" | "642" => {
            "Confira nos dados do cliente se ele é um órgão público e, na prévia, como o pagamento e o serviço se relacionam."
        }
        "323" | "324" | "386" | "1306" => {
            "Esta nota não pode ser cancelada pelo ActaZ. Veja no portal da prefeitura como pedir o cancelamento."
        }
        _ => {
            "Leia a mensagem da prefeitura e corrija os dados antes de tentar de novo. Se continuar, fale com o suporte."
        }
    }
}
