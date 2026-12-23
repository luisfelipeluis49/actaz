//! Write handlers for assisted court-filing packages (#212, ADR 0079).

use std::collections::HashMap;
use std::sync::Arc;

use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::handlers::law::secure_upload::{self, SecureMultipartRequest};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline_workflow::{invalid, parse_local_timestamp};
use crate::models::filing_proof::MAX_PROOF_KILOBYTES;
use crate::models::{FilingPackage, FilingPackagePolicy, LegalCase, LegalCasePolicy, User};
use crate::services::court_filing::credentials;
use crate::services::court_filing::{
    AttachDocumentInput, ChannelCapabilitySource, CourtFiler, CreatePackageInput, DisabledCloudA3Signer, FilingTarget,
    LiveMniTransport, ManualCourtFiler, ManualReceiptInput, PjeMniCourtFiler, SubmitOutcome, attach_document,
    cancel_package, confirm_package, create_package, double_check_package, ensure_channel_runnable,
    ensure_credential_runnable, record_handoff_court_check_with_reason, remove_attachment, run_preflight,
    runnable_channels_for_package, shared_rate_limiter, submit_filing, submit_filing_detached,
};

#[laravel::input]
#[validate(authenticated)]
pub struct StorePackageInput {
    pub title: String,
    pub cnj_number: Option<String>,
    pub petition_kind: String,
    pub deadline_id: Option<i64>,
    pub classe_processual: Option<String>,
    pub assunto_processual: Option<String>,
    pub notes: Option<String>,
    pub double_check_required: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AttachInput {
    pub vault_document_id: i64,
    pub role: String,
    pub label: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmInput {
    pub revision: i64,
    pub acknowledge_content: bool,
    pub double_check_required: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RevisionInput {
    pub revision: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SubmitBotInput {
    pub channel: String,
    pub credential_id: Option<i64>,
    pub revision: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmCourtCheckInput {
    pub revision: i64,
    pub confirmed_absent: bool,
    pub reason: Option<String>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<StorePackageInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    user.authorize(FilingPackagePolicy::create, &ctx.firm.id).await?;

    let package = create_package(
        &legal_case,
        &user,
        CreatePackageInput {
            title: input.title,
            cnj_number: input.cnj_number,
            petition_kind: input.petition_kind,
            deadline_id: input.deadline_id,
            classe_processual: input.classe_processual,
            assunto_processual: input.assunto_processual,
            notes: input.notes,
            double_check_required: input.double_check_required.unwrap_or(false),
        },
    )
    .await?;

    Ok(Redirect::to(format!("/erp/juridico/peticionamento/{}", package.id))
        .with("status", "Pacote de peticionamento criado em rascunho."))
}

pub async fn attach(
    Authenticated(user): Authenticated<User>,
    Params(package_id): Params<i64>,
    Valid(input): Valid<AttachInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (package, legal_case) = FilingPackage::find_visible(&user, ctx.firm.id, package_id).await?;
    user.authorize(FilingPackagePolicy::manage, &package).await?;

    attach_document(
        &package,
        &legal_case,
        &user,
        AttachDocumentInput {
            vault_document_id: input.vault_document_id,
            role: input.role,
            label: input.label,
        },
    )
    .await?;

    Ok(Redirect::to(format!("/erp/juridico/peticionamento/{package_id}"))
        .with("status", "Documento anexado ao pacote."))
}

pub async fn detach(
    Authenticated(user): Authenticated<User>,
    Params((package_id, attachment_id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (package, _legal_case) = FilingPackage::find_visible(&user, ctx.firm.id, package_id).await?;
    user.authorize(FilingPackagePolicy::manage, &package).await?;

    remove_attachment(&package, &user, attachment_id).await?;
    Ok(Redirect::to(format!("/erp/juridico/peticionamento/{package_id}")).with("status", "Anexo removido do pacote."))
}

pub async fn preflight(
    Authenticated(user): Authenticated<User>,
    Params(package_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (package, _legal_case) = FilingPackage::find_visible(&user, ctx.firm.id, package_id).await?;
    user.authorize(FilingPackagePolicy::manage, &package).await?;

    let updated = run_preflight(&package, &user).await?;
    let redirect = Redirect::to(format!("/erp/juridico/peticionamento/{package_id}"));
    if updated.preflight_passed {
        return Ok(redirect.with("status", "Conferência prévia aprovada. Pacote pronto para confirmação."));
    }
    Ok(redirect.with(
        "warning",
        "Conferência prévia encontrou pendências. Revise o checklist antes de confirmar.",
    ))
}

pub async fn confirm(
    Authenticated(user): Authenticated<User>,
    Params(package_id): Params<i64>,
    Valid(input): Valid<ConfirmInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (package, _legal_case) = FilingPackage::find_visible(&user, ctx.firm.id, package_id).await?;
    user.authorize(FilingPackagePolicy::manage, &package).await?;

    confirm_package(
        &package,
        &user,
        input.revision,
        input.acknowledge_content,
        input.double_check_required,
    )
    .await?;

    Ok(Redirect::to(format!("/erp/juridico/peticionamento/{package_id}"))
        .with("status", "Pacote confirmado. Agora você pode registrar o protocolo."))
}

pub async fn double_check(
    Authenticated(user): Authenticated<User>,
    Params(package_id): Params<i64>,
    Valid(input): Valid<RevisionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (package, _legal_case) = FilingPackage::find_visible(&user, ctx.firm.id, package_id).await?;
    user.authorize(FilingPackagePolicy::double_check, &package).await?;

    double_check_package(&package, &user, input.revision).await?;
    Ok(Redirect::to(format!("/erp/juridico/peticionamento/{package_id}"))
        .with("status", "Dupla checagem registrada com sucesso."))
}

pub async fn submit(
    Authenticated(user): Authenticated<User>,
    Params(package_id): Params<i64>,
    request: SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (package, legal_case) = FilingPackage::find_visible(&user, ctx.firm.id, package_id).await?;
    user.authorize(FilingPackagePolicy::manage, &package).await?;

    let upload = secure_upload::parse(request, "receipt", MAX_PROOF_KILOBYTES as usize * 1024).await?;
    let revision = parse_revision(&upload.fields)?;
    let protocol_number = parse_protocol_number(&upload.fields)?;
    let filed_at = parse_filed_at(&upload.fields)?;
    let receipt = ManualReceiptInput {
        protocol_number,
        filed_at,
        receipt_bytes: upload.bytes,
    };

    let outcome = Box::pin(submit_filing(
        &package,
        &legal_case,
        &user,
        revision,
        Some(receipt),
        &ManualCourtFiler,
    ))
    .await?;

    Ok(submit_redirect(package_id, &outcome))
}

pub async fn submit_bot(
    Authenticated(user): Authenticated<User>,
    Params(package_id): Params<i64>,
    caps: Inject<dyn ChannelCapabilitySource>,
    Valid(input): Valid<SubmitBotInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (package, legal_case) = FilingPackage::find_visible(&user, ctx.firm.id, package_id).await?;
    user.authorize(FilingPackagePolicy::manage, &package).await?;

    let target = FilingTarget::from_package_and_case(&package, &legal_case);
    let availability = runnable_channels_for_package(&target, &ctx.firm, user.id, &*caps).await?;
    let _channel = ensure_channel_runnable(&availability, input.channel.trim())?;
    enforce_bot_preconditions(&package, &user)?;
    let credential = credentials::resolve_active_for_actor(ctx.firm.id, user.id, input.credential_id).await?;
    ensure_credential_runnable(&availability, &credential)?;
    let filer = build_mni_filer(user.id, credential.id);
    let outcome = Box::pin(submit_filing_detached(
        package,
        legal_case,
        user,
        input.revision,
        None,
        filer,
    ))
    .await?;

    Ok(submit_redirect(package_id, &outcome))
}

fn enforce_bot_preconditions(package: &FilingPackage, actor: &User) -> laravel::Result<()> {
    if package.handoff_requires_court_check {
        return Err(invalid(
            "handoff",
            "Houve tentativa anterior sem confirmação conclusiva. Registre que você conferiu no tribunal e não encontrou o protocolo antes de enviar automaticamente de novo.",
        ));
    }
    if package.confirmed_by_user_id != Some(actor.id) {
        return Err(laravel::abort_with(
            403,
            "Somente o advogado que confirmou o pacote pode executar o protocolo automatizado (Súmula 115 STJ).",
        ));
    }
    Ok(())
}

fn build_mni_filer(actor_id: i64, credential_id: i64) -> Arc<dyn CourtFiler> {
    Arc::new(PjeMniCourtFiler::new(
        actor_id,
        Some(credential_id),
        Arc::new(LiveMniTransport::default()),
        Arc::new(DisabledCloudA3Signer),
        shared_rate_limiter(),
    ))
}

pub async fn confirm_court_check(
    Authenticated(user): Authenticated<User>,
    Params(package_id): Params<i64>,
    Valid(input): Valid<ConfirmCourtCheckInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (package, _legal_case) = FilingPackage::find_visible(&user, ctx.firm.id, package_id).await?;
    user.authorize(FilingPackagePolicy::manage, &package).await?;

    record_handoff_court_check_with_reason(
        &package,
        &user,
        input.revision,
        input.confirmed_absent,
        input.reason.as_deref(),
    )
    .await?;
    Ok(Redirect::to(format!("/erp/juridico/peticionamento/{package_id}"))
        .with("status", "Conferência no tribunal registrada."))
}

pub async fn cancel(
    Authenticated(user): Authenticated<User>,
    Params(package_id): Params<i64>,
    Valid(input): Valid<RevisionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (package, _legal_case) = FilingPackage::find_visible(&user, ctx.firm.id, package_id).await?;
    user.authorize(FilingPackagePolicy::manage, &package).await?;

    cancel_package(&package, &user, input.revision).await?;
    Ok(Redirect::to(format!("/erp/juridico/peticionamento/{package_id}"))
        .with("status", "Pacote de peticionamento cancelado."))
}

fn parse_revision(fields: &HashMap<String, String>) -> laravel::Result<i64> {
    fields
        .get("revision")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .ok_or_else(|| invalid("revision", "Revisão do pacote inválida."))
}

fn parse_protocol_number(fields: &HashMap<String, String>) -> laravel::Result<String> {
    let number = fields
        .get("protocol_number")
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| invalid("protocol_number", "Informe o número do protocolo."))?;
    if number.chars().count() > 120 {
        return Err(invalid("protocol_number", "Use no máximo 120 caracteres."));
    }
    Ok(number.to_string())
}

fn parse_filed_at(fields: &HashMap<String, String>) -> laravel::Result<laravel::time::Timestamp> {
    let Some(raw) = fields.get("filed_at").map(|v| v.trim()).filter(|v| !v.is_empty()) else {
        return Ok(laravel::now().timestamp());
    };
    parse_local_timestamp(raw).ok_or_else(|| invalid("filed_at", "Informe uma data e hora válidas."))
}

fn submit_redirect(package_id: i64, outcome: &SubmitOutcome) -> Redirect {
    let redirect = Redirect::to(format!("/erp/juridico/peticionamento/{package_id}"));
    match outcome {
        SubmitOutcome::Filed {
            manifest_drifted: true,
            ..
        } => redirect.with(
            "status",
            "Protocolo registrado e comprovante arquivado no Cofre. O pacote, a instância, o sigilo ou os anexos no Cofre diferiam da confirmação original; a divergência foi registrada na auditoria.",
        ),
        SubmitOutcome::Filed { .. } => {
            redirect.with("status", "Protocolo registrado e comprovante arquivado no Cofre.")
        }
        SubmitOutcome::HandoffRequired {
            package,
            secondary_protocol,
            court_message,
            ..
        } => redirect.with(
            "warning",
            format_handoff_warning(
                package.protocol_number_text().as_deref(),
                secondary_protocol.as_deref(),
                court_message.as_deref(),
            ),
        ),
        SubmitOutcome::AlreadyFiledLateReply {
            matches_existing: true,
            ..
        } => redirect.with("status", "O tribunal confirmou o protocolo já registrado para este pacote."),
        SubmitOutcome::AlreadyFiledLateReply {
            matches_existing: false,
            ..
        } => redirect.with(
            "warning",
            "Atenção: o tribunal respondeu tardiamente com outro protocolo para um pacote que já constava como protocolado. Confira nos autos se houve protocolo em duplicidade.",
        ),
        SubmitOutcome::Failed { error_code, .. } => redirect.with("warning", format_submit_failure_message(error_code)),
    }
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
    match error_code {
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
