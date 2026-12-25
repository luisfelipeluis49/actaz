//! What the page says after an NFS-e request. The words of the authority are shown only on the invoice and never
//! go into the session (#439, #459).

use crate::services::nfse::{CancellationOutcome, NfseDocumentSummary};

const REPLACED: &str =
    "A nota já foi substituída por outra, que continua válida. Registre a nota substituta na fatura.";

/// The authority showed a note that ActaZ could not confirm. The number is the only part that is the authority's.
fn after_sighting(doc: &NfseDocumentSummary) -> Option<String> {
    if doc.status != "incerta" || doc.rejection_code.as_deref() != Some("NOTA_LOCALIZADA") {
        return None;
    }
    let note = match doc.nfse_number.as_deref() {
        Some(number) => format!("a nota nº {number}"),
        None => "uma nota".to_owned(),
    };
    let guidance = doc.rejection_guidance.as_deref().unwrap_or_default();
    let text =
        format!("A autoridade fiscal informou {note} para esta tentativa, mas o ActaZ não conseguiu confirmá-la.");
    Some(format!("{text} {guidance}").trim().to_owned())
}

pub(super) fn after_issue(doc: &NfseDocumentSummary) -> String {
    if let Some(text) = after_sighting(doc) {
        return text;
    }
    let text = match doc.status.as_str() {
        "autorizada" if doc.environment == "homologacao" => {
            "NFS-e de teste autorizada em Homologação (SEM VALOR FISCAL; a fatura real não foi alterada)."
        }
        "autorizada" if doc.invoice_out_of_sync => {
            "NFS-e autorizada e salva, mas a fatura ainda não foi atualizada. Veja o motivo na fatura."
        }
        "autorizada" => "NFS-e autorizada com sucesso pela autoridade fiscal.",
        "validada_teste" if doc.rejection_code.as_deref() == Some("TESTE_COM_NOTA") => {
            "Envio validado em modo de teste, mas a resposta cita uma nota. Veja o número na fatura e confira no portal da autoridade fiscal."
        }
        "validada_teste" => "Envio validado em modo de teste (SEM VALOR FISCAL): nenhuma nota fiscal foi criada.",
        "incerta" => doc.rejection_guidance.as_deref().unwrap_or(
            "Resultado incerto na transmissão. Consulte o resultado na autoridade fiscal antes de qualquer nova ação.",
        ),
        _ => "A autoridade fiscal rejeitou a NFS-e. Veja o motivo e como corrigir na fatura.",
    };
    text.to_owned()
}

pub(super) fn after_lookup(doc: &NfseDocumentSummary) -> String {
    if let Some(text) = after_sighting(doc) {
        return text;
    }
    let guidance = doc.rejection_guidance.as_deref().unwrap_or_default();
    let text = match doc.status.as_str() {
        "autorizada" if doc.invoice_out_of_sync => {
            "Consulta concluída: a NFS-e autorizada foi salva, mas a fatura ainda não foi atualizada. Veja o motivo na fatura."
        }
        "autorizada" if doc.environment == "homologacao" => {
            "Consulta concluída: a NFS-e de teste foi confirmada em Homologação (SEM VALOR FISCAL; a fatura real não foi alterada)."
        }
        "autorizada" => "Consulta concluída: a NFS-e autorizada foi confirmada e sincronizada com a fatura.",
        "cancelada" if doc.replaced => REPLACED,
        "cancelada" => "Consulta concluída: o cancelamento foi confirmado pela autoridade fiscal.",
        // The message quotes why the authority refused the resend; the guidance is ActaZ's own.
        "nao_localizada" if doc.rejection_code.as_deref() == Some("REENVIO_RECUSADO") => {
            return format!("O reenvio foi recusado. {guidance}").trim().to_owned();
        }
        // Both texts are ActaZ's own in this state.
        "nao_localizada" => {
            let message = doc.rejection_message.as_deref().unwrap_or_default();
            return format!("{message} {guidance}").trim().to_owned();
        }
        "cancelando" => {
            "A consulta não confirmou o cancelamento, e isso não prova que ele falhou. A nota continua com o cancelamento pendente."
        }
        _ => {
            let pending = "A consulta não confirmou o resultado. A situação continua como 'NFS-e incerta'.";
            return format!("{pending} {guidance}").trim().to_owned();
        }
    };
    text.to_owned()
}

pub(super) fn after_cancellation(doc: &NfseDocumentSummary, outcome: CancellationOutcome) -> &'static str {
    match outcome {
        CancellationOutcome::Cancelled if doc.replaced => REPLACED,
        CancellationOutcome::Cancelled => {
            "NFS-e cancelada na autoridade fiscal. Agora você pode cancelar a fatura ou emitir nova NFS-e se desejar."
        }
        CancellationOutcome::LookupFailed => {
            "A consulta sobre o cancelamento não teve uma resposta clara, então nenhum novo pedido foi enviado. Consulte o resultado em alguns minutos."
        }
        CancellationOutcome::NoReply => {
            "O pedido de cancelamento foi enviado, mas a autoridade fiscal não confirmou o resultado. Consulte o resultado antes de cancelar a fatura ou emitir de novo."
        }
        CancellationOutcome::RefusalUnconfirmed => {
            "A autoridade fiscal recusou o cancelamento, e a consulta de confirmação não teve resposta. Veja o motivo na fatura e consulte o resultado."
        }
    }
}
