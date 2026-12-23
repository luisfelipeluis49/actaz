//! What the lawyer sees after a filing attempt (#457, ADR 0079).

use laravel::inertia::{self, props};
use laravel::prelude::*;

use crate::services::court_filing::SubmitOutcome;

/// Returns to the package with a message. A number that could not be saved gets a page of its own: it
/// needs neither the database nor the session, and either may be what just failed.
pub(super) fn submit_response(package_id: i64, outcome: &SubmitOutcome) -> Response {
    match outcome {
        SubmitOutcome::ProtocolNotSaved { protocol_number } => inertia::render(
            "Erp/Law/FilingPackages/ProtocolNotSaved",
            props! { package_id => package_id, protocol_number => protocol_number.as_str() },
        )
        .with_header("cache-control", "private, no-store")
        .into_response(),
        saved => submit_redirect(package_id, saved).into_response(),
    }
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
        SubmitOutcome::AlreadyFiledLateReply { matches_existing, .. } => late_reply_message(*matches_existing),
        SubmitOutcome::ProtocolNotSaved { .. } | SubmitOutcome::Interrupted => (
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

fn late_reply_message(matches_existing: bool) -> (&'static str, String) {
    if matches_existing {
        return (
            "status",
            "O tribunal confirmou o protocolo já registrado para este pacote.".to_owned(),
        );
    }
    (
        "warning",
        "Atenção: o tribunal respondeu tardiamente com outro protocolo para um pacote que já constava como protocolado. Confira nos autos se houve protocolo em duplicidade.".to_owned(),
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

fn format_submit_failure_message(error_code: &str) -> &'static str {
    if let Some(message) = a1_certificate_failure_message(error_code) {
        return message;
    }
    match error_code {
        "missing_active_credential" | "firm_a1_custody_disabled" => {
            "O certificado foi revogado ou a custódia de certificados A1 foi desativada antes do envio; nada foi enviado ao tribunal."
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
        "certificate_reader_busy" => {
            "O leitor de certificados está ocupado no momento. Aguarde alguns instantes e tente novamente; nada foi enviado ao tribunal."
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

/// The stored A1 certificate cannot be used, so the lawyer has to replace it.
fn a1_certificate_failure_message(error_code: &str) -> Option<&'static str> {
    let message = match error_code {
        "a1_wrong_pin" => {
            "A senha do certificado A1 cadastrado está incorreta. Atualize o certificado em Certificados de peticionamento e tente novamente; nada foi enviado ao tribunal."
        }
        "a1_certificate_expired" => {
            "O certificado A1 cadastrado está expirado. Cadastre um novo e-CPF em Certificados de peticionamento; nada foi enviado ao tribunal."
        }
        "a1_certificate_not_yet_valid" => {
            "O certificado A1 cadastrado ainda não está vigente; nada foi enviado ao tribunal."
        }
        "a1_cnpj_not_allowed" => {
            "Certificados de pessoa jurídica (e-CNPJ) não são aceitos. Cadastre seu e-CPF pessoal; nada foi enviado ao tribunal."
        }
        "a1_several_private_keys" => {
            "O arquivo do certificado A1 cadastrado tem mais de uma chave privada. Exporte novamente só o seu e-CPF e cadastre-o em Certificados de peticionamento; nada foi enviado ao tribunal."
        }
        "a1_missing_mac" => {
            "O arquivo do certificado A1 cadastrado não tem a verificação de integridade por senha. Exporte o certificado novamente, com senha, e cadastre-o em Certificados de peticionamento; nada foi enviado ao tribunal."
        }
        "a1_pbes2_triple_des" => {
            "O arquivo do certificado A1 cadastrado usa um formato de criptografia 3DES que não é aceito. Exporte o certificado novamente com criptografia AES e cadastre-o em Certificados de peticionamento; nada foi enviado ao tribunal."
        }
        _ => return None,
    };
    Some(message)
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
        for code in ["a1_several_private_keys", "a1_missing_mac", "a1_pbes2_triple_des"] {
            let refused = format_submit_failure_message(code);
            assert!(
                refused.contains("cadastre-o") && refused.contains("nada foi enviado"),
                "{code}"
            );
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
