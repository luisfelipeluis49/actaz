//! Codes and wording ActaZ itself stores on a document, the same for every authority (#459, ADR 0086).
//! Text that depends on the authority is in `ProviderTexts`.

use super::contract::StateText;
use super::provider::NfseTransportError;

pub(super) const CODE_CONFLICT: &str = "CONFLITO_NOTA";
pub(super) const CODE_MISSING_ISSUE_DATE: &str = "DATA_EMISSAO_AUSENTE";
/// On a `cancelada` document: the authority replaced the note, and the substitute is valid.
pub(super) const CODE_REPLACED: &str = "NOTA_SUBSTITUIDA";
/// A lookup returned a note that could not be read, chosen or matched to this number. Whoever sent it, the attempt must
/// not be closed as one that left nothing behind.
pub(super) const CODE_NOTE_SEEN: &str = "NOTA_LOCALIZADA";
pub(super) const CODE_LOOKUP_UNANSWERED: &str = "CONSULTA_SEM_RESPOSTA";
pub(super) const CODE_CANCEL_UNCONFIRMED: &str = "CANCELAMENTO_SEM_RESPOSTA";
pub(super) const CODE_CANCEL_NOT_FOUND: &str = "CANCELAMENTO_NAO_LOCALIZADO";
pub(super) const CODE_NOT_FOUND: &str = "NAO_LOCALIZADA";
/// `nao_localizada` in a test mode that never creates a note, so there was nothing to find.
pub(super) const CODE_TEST_KEEPS_NOTHING: &str = "TESTE_SEM_REGISTRO";

pub(super) const LOOKUP_UNANSWERED: &str = "A última consulta não teve uma resposta clara da autoridade fiscal.";

pub(super) const CANCEL_LOOKUP_UNANSWERED: StateText = StateText {
    message: "A última consulta sobre o cancelamento não teve resposta. A nota continua com o cancelamento pendente.",
    guidance: "Consulte o resultado de novo em alguns minutos.",
};

pub(super) const CANCEL_UNCONFIRMED: StateText = StateText {
    message: "O pedido de cancelamento foi enviado, mas a autoridade fiscal não confirmou o resultado.",
    guidance: "Consulte o resultado antes de cancelar a fatura ou emitir de novo.",
};

pub(super) const REFUSAL_UNCONFIRMED_GUIDANCE: &str =
    "A consulta feita depois da recusa não teve resposta. Consulte o resultado antes de pedir o cancelamento de novo.";

pub(super) const NOTHING_SENT_GUIDANCE: &str = "Nada foi enviado à autoridade fiscal: a consulta que o ActaZ faz antes do envio não teve uma resposta clara. Consulte de novo ou peça a um administrador para encerrar a tentativa.";

/// The same stop during a resend: the earlier request keeps its unknown result.
pub(super) const RESEND_STOPPED_GUIDANCE: &str = "Nada foi enviado desta vez: a consulta que o ActaZ faz antes do envio não teve uma resposta clara. O resultado do envio anterior continua desconhecido. Consulte de novo.";

pub(super) const NOTHING_SENT_NOT_FOUND: StateText = StateText {
    message: "A autoridade fiscal não localizou nota para este número, e o ActaZ ainda não enviou nada.",
    guidance: "Abra a prévia para enviar ou peça a um administrador para encerrar a tentativa.",
};

pub(super) const REPLACED_GUIDANCE: &str =
    "A nota substituta continua válida. Registre-a na fatura. O ActaZ não emite outra nota para esta fatura.";

pub(super) fn replaced_message(substitute_key: Option<&str>) -> String {
    match substitute_key {
        Some(key) => format!("A nota foi cancelada por substituição. Chave de acesso da nota substituta: {key}."),
        None => "A nota foi cancelada por substituição.".to_owned(),
    }
}

/// Code and message to store when a lookup did not settle anything.
pub(super) fn unanswered(error: &NfseTransportError) -> (&str, &str) {
    match error {
        NfseTransportError::UnclearReply { code, message } => (code, message),
        _ => (CODE_LOOKUP_UNANSWERED, LOOKUP_UNANSWERED),
    }
}
