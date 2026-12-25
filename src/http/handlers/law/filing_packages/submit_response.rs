//! What the lawyer sees after a filing attempt (#457, ADR 0079).

use laravel::prelude::*;
use serde_json::json;

use crate::http::middleware::LastWord;
use crate::services::court_filing::mni_cert::a1_certificate_failure_message;
use crate::services::court_filing::{SubmitOutcome, UnsavedAnswer};

/// An answer that could not be saved gets a page of its own, because nothing else has it any more. The page needs
/// neither the database nor the session: either may be what just failed.
pub(super) fn answer_not_saved(last_word: &LastWord, package_id: i64, answer: &UnsavedAnswer) -> Response {
    last_word.say(
        "Erp/Law/FilingPackages/AnswerNotSaved",
        &format!("/erp/juridico/peticionamento/{package_id}"),
        json!({
            "package_id": package_id,
            "may_have_been_sent": answer.may_have_been_sent,
            "accepted": answer.accepted,
            "protocol_number": answer.protocol_number,
            "secondary_protocol_number": answer.secondary_protocol,
            "court_filed_at": answer.filed_at,
            "court_message": answer.court_message,
            "kept_on_disk": answer.kept_on_disk,
        }),
    )
}

/// Returns to the package with a message.
pub(super) fn submit_response(package_id: i64, outcome: &SubmitOutcome) -> Response {
    submit_redirect(package_id, outcome).into_response()
}

fn submit_redirect(package_id: i64, outcome: &SubmitOutcome) -> Redirect {
    let (level, message) = match outcome {
        SubmitOutcome::Filed { manifest_drifted, .. } => ("status", filed_message(*manifest_drifted).to_owned()),
        SubmitOutcome::HandoffRequired {
            package,
            secondary_protocol,
            court_message,
            ..
        } => (
            "warning",
            format_handoff_warning(
                package.protocol_number_text().as_deref(),
                secondary_protocol.as_deref(),
                court_message.as_deref(),
            ),
        ),
        SubmitOutcome::AlreadyFiledLateReply { other_protocol, .. } => late_reply_message(other_protocol.as_deref()),
        SubmitOutcome::AnswerNotSaved(_) | SubmitOutcome::Interrupted => (
            "warning",
            "O envio foi interrompido. A petição pode ter sido protocolada no tribunal; confira nos autos antes de tentar enviar novamente.".to_owned(),
        ),
        SubmitOutcome::Failed { error_code, .. } => ("warning", format_submit_failure_message(error_code).to_owned()),
    };
    Redirect::to(format!("/erp/juridico/peticionamento/{package_id}")).with(level, message)
}

fn filed_message(manifest_drifted: bool) -> &'static str {
    if manifest_drifted {
        return "Protocolo registrado e comprovante arquivado no Cofre. O pacote, a instância, o sigilo ou os anexos no Cofre diferiam da confirmação original; a divergência foi registrada na auditoria.";
    }
    "Protocolo registrado e comprovante arquivado no Cofre."
}

fn late_reply_message(other_protocol: Option<&str>) -> (&'static str, String) {
    let Some(other) = other_protocol else {
        return (
            "status",
            "O tribunal confirmou o protocolo já registrado para este pacote.".to_owned(),
        );
    };
    (
        "warning",
        format!(
            "Atenção: o tribunal respondeu tardiamente com outro protocolo ({other}) para um pacote que já constava como protocolado. Confira nos autos se houve protocolo em duplicidade."
        ),
    )
}

fn format_handoff_warning(
    primary_protocol: Option<&str>,
    secondary_protocol: Option<&str>,
    court_message: Option<&str>,
) -> String {
    let mut base = match secondary_protocol {
        Some(second) => dual_protocol_warning(primary_protocol, second),
        None => "Ação manual necessária: confira no tribunal antes de tentar de novo.".to_string(),
    };
    if let Some(msg) = court_message.map(str::trim).filter(|m| !m.is_empty()) {
        let safe = msg.replace(['«', '»'], "\"");
        base.push_str(&format!(" Mensagem do tribunal: «{safe}»."));
    }
    base
}

/// The case or its documents changed after the lawyer confirmed them. Nothing was sent.
fn changed_content_message(error_code: &str) -> Option<&'static str> {
    match error_code {
        "case_secrecy_changed" | "attachment_secrecy_changed" => Some(
            "O sigilo do processo ou de um documento mudou durante a preparação do envio. Nada foi enviado ao tribunal; revise o pacote e confirme novamente.",
        ),
        "attachment_missing_from_vault" => Some(
            "Um documento do pacote não está mais no Cofre. Nada foi enviado ao tribunal; revise os anexos e confirme novamente.",
        ),
        _ => None,
    }
}

fn format_submit_failure_message(error_code: &str) -> &'static str {
    if let Some(message) = a1_certificate_failure_message(error_code).or_else(|| changed_content_message(error_code)) {
        return message;
    }
    match error_code {
        "missing_active_credential" | "firm_a1_custody_disabled" => {
            "O certificado foi revogado ou a custódia de certificados A1 foi desativada antes do envio; nada foi enviado ao tribunal."
        }
        "preparation_timeout" => {
            "A preparação do envio demorou demais, porque o leitor de certificados ou os documentos ocuparam o servidor. Nada foi enviado e você pode tentar novamente."
        }
        "claim_lost_before_send" => {
            "O pacote mudou enquanto o envio era preparado. Nada foi enviado nesta tentativa; confira o estado do pacote antes de continuar."
        }
        "claim_check_failed" => {
            "Não foi possível confirmar o estado do pacote antes do envio. Nada foi enviado e você pode tentar novamente."
        }
        "court_connection_failed" => {
            "Não foi possível conectar ao servidor do tribunal. Nada foi enviado e você pode tentar novamente."
        }
        "court_dns_failed" => {
            "Não foi possível resolver o endereço do servidor do tribunal. Nada foi enviado e você pode tentar novamente."
        }
        "court_tls_handshake_failed" => {
            "Falha na negociação TLS com o servidor do tribunal. Nada foi enviado e você pode tentar novamente."
        }
        "court_rate_limited" => {
            "Limite local de envios ao tribunal atingido. Aguarde alguns instantes e tente novamente; nada foi enviado."
        }
        "mni_server_busy" => {
            "Muitos envios grandes em andamento no momento. Aguarde alguns instantes e tente novamente; nada foi enviado."
        }
        _ => "Não foi possível concluir o protocolo.",
    }
}

fn dual_protocol_warning(primary_protocol: Option<&str>, second: &str) -> String {
    match primary_protocol {
        Some(first) => format!(
            "Atenção: a resposta do tribunal foi inconclusiva e citou dois números diferentes ({first} e {second}). Confira nos autos antes de tentar de novo."
        ),
        None => format!(
            "Atenção: a resposta do tribunal foi inconclusiva e citou o número {second}. Confira nos autos antes de tentar de novo."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_messages_cover_pin_expiry_and_pre_send_connect_errors() {
        let pin = format_submit_failure_message("a1_wrong_pin");
        assert!(pin.contains("senha") && pin.contains("nada foi enviado"));
        let expired = format_submit_failure_message("a1_certificate_expired");
        assert!(expired.contains("expirado") && expired.contains("nada foi enviado"));
        for code in [
            "a1_several_private_keys",
            "a1_missing_mac",
            "a1_pbes2_triple_des",
            "invalid_a1_certificate",
        ] {
            let refused = format_submit_failure_message(code);
            assert!(
                refused.contains("cadastre-o") && refused.contains("nada foi enviado"),
                "{code}"
            );
        }
        for code in [
            "certificate_cpf_mismatch",
            "certificate_cpf_not_recorded",
            "case_secrecy_changed",
            "attachment_secrecy_changed",
            "attachment_missing_from_vault",
        ] {
            let refused = format_submit_failure_message(code).to_lowercase();
            assert!(refused.contains("nada foi enviado"), "{code}");
        }
        let conn = format_submit_failure_message("court_connection_failed");
        assert!(conn.contains("Nada foi enviado") && conn.contains("tentar novamente"));
        let tls = format_submit_failure_message("court_tls_handshake_failed");
        assert!(tls.contains("TLS") && tls.contains("Nada foi enviado"));
    }

    #[test]
    fn court_message_framing_neutralizes_guillemets() {
        let warning = format_handoff_warning(None, None, Some("Processo «arquivado» pelo juízo"));
        assert!(warning.contains("Mensagem do tribunal: «Processo \"arquivado\" pelo juízo»."));
    }
}
