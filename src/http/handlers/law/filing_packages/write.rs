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
    AttachDocumentInput, CourtFiler, CreatePackageInput, DisabledCloudA3Signer, LiveBrowserFilingRunner,
    LiveMniTransport, ManualCourtFiler, ManualReceiptInput, PJE_BROWSER_CHANNEL, PJE_MNI_CHANNEL, PjeBrowserCourtFiler,
    PjeMniCourtFiler, SubmitOutcome, attach_document, cancel_package, confirm_package, create_package,
    double_check_package, pje_mni_enabled, pje_rpa_enabled, remove_attachment, run_preflight, shared_rate_limiter,
    submit_filing,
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
    Valid(input): Valid<SubmitBotInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (package, legal_case) = FilingPackage::find_visible(&user, ctx.firm.id, package_id).await?;
    user.authorize(FilingPackagePolicy::manage, &package).await?;

    enforce_pje_court_system(&package)?;
    let channel = validate_bot_channel(input.channel.trim())?;
    enforce_signer_ownership(&package, &user)?;
    let credential = credentials::resolve_active_for_actor(ctx.firm.id, user.id, input.credential_id).await?;
    let filer = build_bot_filer(channel, user.id, credential.id);

    let outcome = Box::pin(submit_filing(
        &package,
        &legal_case,
        &user,
        input.revision,
        None,
        filer.as_ref(),
    ))
    .await?;

    Ok(submit_redirect(package_id, &outcome))
}

fn enforce_pje_court_system(package: &FilingPackage) -> laravel::Result<()> {
    if !matches!(package.court_system.as_str(), "pje" | "pje_mni") {
        return Err(invalid(
            "court_system",
            "Protocolo automático disponível apenas para processos em tribunais PJe.",
        ));
    }
    Ok(())
}

fn validate_bot_channel(channel: &str) -> laravel::Result<&'static str> {
    match channel {
        PJE_MNI_CHANNEL if pje_mni_enabled() => Ok(PJE_MNI_CHANNEL),
        PJE_MNI_CHANNEL => Err(invalid(
            "channel",
            "O canal PJe MNI não está habilitado neste ambiente.",
        )),
        PJE_BROWSER_CHANNEL if pje_rpa_enabled() => Ok(PJE_BROWSER_CHANNEL),
        PJE_BROWSER_CHANNEL => Err(invalid(
            "channel",
            "O canal PJe RPA (navegador controlado) não está habilitado neste ambiente.",
        )),
        _ => Err(invalid("channel", "Canal de protocolo automatizado inválido.")),
    }
}

fn enforce_signer_ownership(package: &FilingPackage, actor: &User) -> laravel::Result<()> {
    if package.confirmed_by_user_id != Some(actor.id) {
        return Err(laravel::abort_with(
            403,
            "Somente o advogado que confirmou o pacote pode executar o protocolo automatizado (Súmula 115 STJ).",
        ));
    }
    Ok(())
}

fn build_bot_filer(channel: &'static str, actor_id: i64, credential_id: i64) -> Box<dyn CourtFiler> {
    if channel == PJE_MNI_CHANNEL {
        return Box::new(PjeMniCourtFiler::new(
            actor_id,
            Some(credential_id),
            Arc::new(LiveMniTransport),
            Arc::new(DisabledCloudA3Signer),
            shared_rate_limiter(),
        ));
    }
    Box::new(PjeBrowserCourtFiler::new(
        actor_id,
        Some(credential_id),
        Arc::new(LiveBrowserFilingRunner),
        shared_rate_limiter(),
    ))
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
        SubmitOutcome::Filed { .. } => {
            redirect.with("status", "Protocolo registrado e comprovante arquivado no Cofre.")
        }
        SubmitOutcome::HandoffRequired { .. } => {
            redirect.with("warning", "Ação manual necessária no portal do tribunal.")
        }
        SubmitOutcome::Failed { .. } => redirect.with("warning", "Não foi possível concluir o protocolo."),
    }
}
