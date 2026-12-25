//! Certificate Custody Vault HTTP handlers (Cloud A3 preferred + opt-in A1) (#359, ADR 0079).

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::http::handlers::law::filing_member_cpfs::member_cpf_views;
use crate::http::handlers::law::secure_upload::{self, SecureMultipartRequest};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline_workflow::{invalid, parse_local_timestamp};
use crate::models::filing_credential::{action_label, kind_label, provider_label, status_label};
use crate::models::{CertificateUsageLog, FilingCredential, FilingCredentialPolicy, FilingMemberCpf, User};
use crate::services::court_filing::credentials::{
    self, EnrollA1Input, EnrollCloudA3Input, InspectedA1Certificate, MAX_PFX_BYTES, SecretBytes,
};
use crate::services::court_filing::{
    ChannelCapabilitySource, CourtInstance, HomologationProbeInput, all_homologation_endpoints,
    pje_mni_homologation_enabled, run_homologation_probe,
};
use crate::support::pseudonym::readable_name;

#[laravel::input]
#[validate(authenticated)]
pub struct A1OptInInput {
    pub enabled: bool,
    pub acknowledged: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct EnrollCloudA3Request {
    pub provider: String,
    pub label: String,
    pub subject_cn: String,
    pub oab_masked: Option<String>,
    pub issuer_cn: Option<String>,
    pub serial_number: Option<String>,
    pub expires_at: Option<String>,
    pub credential_ref: String,
    pub consent_accepted: bool,
    pub consent_version: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct HomologationProbeRequest {
    pub court_code: String,
    pub instance: String,
    pub credential_id: i64,
}

#[derive(Serialize)]
struct HomologationCourtView {
    court_code: &'static str,
    court_name: &'static str,
    instance: &'static str,
    enabled: bool,
}

#[derive(Serialize)]
struct CredentialView {
    id: i64,
    user_id: i64,
    owner_name: Option<String>,
    kind: String,
    kind_label: &'static str,
    provider: String,
    provider_label: &'static str,
    label: String,
    subject_cn: String,
    oab_masked: Option<String>,
    issuer_cn: Option<String>,
    serial_number: Option<String>,
    expires_at: Option<Timestamp>,
    status: String,
    status_label: &'static str,
    consented_at: Timestamp,
    consent_version: String,
    revoked_at: Option<Timestamp>,
    can_revoke: bool,
    created_at: Timestamp,
}

#[derive(Serialize)]
struct UsageLogView {
    id: i64,
    credential_id: Option<i64>,
    user_id: Option<i64>,
    actor_label: Option<String>,
    filing_package_id: Option<i64>,
    action: String,
    action_label: &'static str,
    outcome: String,
    court_code: Option<String>,
    created_at: Timestamp,
}

async fn credential_and_log_views(
    firm_id: i64,
    actor_id: i64,
    is_admin: bool,
) -> laravel::Result<(Vec<CredentialView>, Vec<UsageLogView>)> {
    let raw_creds = load_credentials(firm_id, actor_id, is_admin).await?;
    let raw_logs = load_usage_logs(firm_id, actor_id, is_admin).await?;
    let names = load_names(&raw_creds, &raw_logs).await?;
    let credentials = map_credentials(raw_creds, &names, actor_id, is_admin);
    Ok((credentials, map_usage_logs(raw_logs, &names)))
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    caps: Inject<dyn ChannelCapabilitySource>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FilingCredentialPolicy::view_any, &ctx.firm.id).await?;
    let is_admin = FilingCredentialPolicy::manage_a1_opt_in(&user, &ctx.firm).await;
    let can_enroll = FilingCredentialPolicy::enroll(&user, &ctx.firm.id).await;
    let cap = caps.capabilities("", &ctx.firm);

    let (credentials, usage_logs) = credential_and_log_views(ctx.firm.id, user.id, is_admin).await?;
    let own_cpf_on_file = FilingMemberCpf::for_member(ctx.firm.id, user.id).await?.is_some();
    let member_cpfs = member_cpf_views(&ctx.firm, is_admin).await?;

    Ok(inertia::render(
        "Erp/Law/FilingCredentials/Index",
        props! {
            firm => ctx.firm.clone(),
            firm_a1_custody_enabled => ctx.firm.court_filing_a1_custody_enabled,
            firm_a1_opted_in_at => ctx.firm.court_filing_a1_opted_in_at,
            is_admin => is_admin,
            can_enroll => can_enroll,
            credentials => credentials,
            usage_logs => usage_logs,
            cloud_a3_available => cap.cloud_a3_available,
            pje_mni_enabled => cap.mni_switch_on && cap.mni_implemented,
            pje_rpa_enabled => cap.browser_implemented,
            own_cpf_on_file => own_cpf_on_file,
            member_cpfs => member_cpfs,
            homologation_enabled => pje_mni_homologation_enabled(),
            homologation_courts => homologation_court_views(),
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

fn homologation_court_views() -> Vec<HomologationCourtView> {
    all_homologation_endpoints()
        .iter()
        .map(|e| HomologationCourtView {
            court_code: e.court_code,
            court_name: e.court_name,
            instance: e.instance.as_str(),
            enabled: e.is_enabled(),
        })
        .collect()
}

pub async fn update_a1_opt_in(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<A1OptInInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let updated = credentials::set_firm_a1_custody(&ctx.firm, &user, input.enabled, input.acknowledged).await?;
    let msg = if updated.court_filing_a1_custody_enabled {
        "Custódia opt-in de certificado A1 habilitada para o escritório."
    } else {
        "Custódia opt-in de certificado A1 desabilitada para o escritório."
    };
    Ok(Redirect::to("/erp/juridico/certificados").with("status", msg))
}

pub async fn enroll_cloud_a3(
    Authenticated(user): Authenticated<User>,
    caps: Inject<dyn ChannelCapabilitySource>,
    Valid(input): Valid<EnrollCloudA3Request>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FilingCredentialPolicy::enroll, &ctx.firm.id).await?;
    if !caps.capabilities("", &ctx.firm).cloud_a3_available {
        return Err(invalid(
            "provider",
            "Certificado A3 em nuvem ainda não está disponível porque exige conta de integrador em um provedor credenciado.",
        ));
    }
    let expires_at = parse_optional_timestamp(input.expires_at.as_deref())?;

    credentials::enroll_cloud_a3(
        ctx.firm.id,
        &user,
        EnrollCloudA3Input {
            provider: input.provider,
            label: input.label,
            subject_cn: input.subject_cn,
            oab_masked: input.oab_masked,
            issuer_cn: input.issuer_cn,
            serial_number: input.serial_number,
            expires_at,
            credential_ref: SecretBytes::from_string(input.credential_ref),
            consent_accepted: input.consent_accepted,
            consent_version: input.consent_version,
        },
    )
    .await?;

    Ok(Redirect::to("/erp/juridico/certificados").with("status", "Certificado A3 em nuvem cadastrado com sucesso."))
}

/// Step 1 of A1 enrollment: reads holder, masked CPF, issuer, serial and validity directly from
/// the uploaded `.pfx`/`.p12` without storing anything (#457).
pub async fn inspect_a1(
    Authenticated(user): Authenticated<User>,
    request: SecureMultipartRequest,
) -> laravel::Result<Json<InspectedA1Certificate>> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FilingCredentialPolicy::enroll, &ctx.firm.id).await?;
    if !ctx.firm.court_filing_a1_custody_enabled {
        return Err(invalid(
            "a1_custody",
            "Custódia de certificado A1 não habilitada pelo administrador do escritório.",
        ));
    }
    let mut upload = secure_upload::parse(request, "pfx", MAX_PFX_BYTES).await?;
    let pfx_bytes = SecretBytes::new(std::mem::take(&mut upload.bytes));
    let pin = SecretBytes::from_string(upload.fields.remove("pin").unwrap_or_default());
    let inspected = credentials::inspect_a1_for_member(ctx.firm.id, user.id, &pfx_bytes, &pin).await?;
    Ok(Json(inspected))
}

pub async fn enroll_a1(
    Authenticated(user): Authenticated<User>,
    request: SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FilingCredentialPolicy::enroll, &ctx.firm.id).await?;
    let upload = secure_upload::parse(request, "pfx", MAX_PFX_BYTES).await?;
    let input = parse_enroll_a1_upload(upload)?;
    credentials::enroll_a1_certificate(&ctx.firm, &user, input).await?;

    Ok(Redirect::to("/erp/juridico/certificados")
        .with("status", "Certificado A1 cadastrado em custódia criptografada."))
}

fn parse_enroll_a1_upload(mut upload: secure_upload::SecureUpload) -> laravel::Result<EnrollA1Input> {
    let pfx_bytes = SecretBytes::new(std::mem::take(&mut upload.bytes));
    let pin = SecretBytes::from_string(upload.fields.remove("pin").unwrap_or_default());
    let consent_accepted = matches!(
        upload.fields.get("consent_accepted").map(|v| v.trim()),
        Some("true" | "1" | "on")
    );
    let confirmed_fingerprint = upload
        .fields
        .remove("confirmed_fingerprint")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            invalid(
                "pfx",
                "Leia e confirme os dados extraídos do certificado antes de cadastrar.",
            )
        })?;
    Ok(EnrollA1Input {
        label: upload.fields.remove("label").unwrap_or_default(),
        oab_masked: upload.fields.remove("oab_masked"),
        pfx_bytes,
        pin,
        consent_accepted,
        consent_version: upload.fields.remove("consent_version").unwrap_or_default(),
        confirmed_fingerprint: Some(confirmed_fingerprint),
    })
}

pub async fn homologation_probe(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<HomologationProbeRequest>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let instance = CourtInstance::parse(Some(&input.instance))
        .ok_or_else(|| invalid("instance", "Selecione uma instância válida para homologação."))?;
    let outcome = run_homologation_probe(
        &ctx.firm,
        &user,
        HomologationProbeInput {
            court_code: input.court_code,
            instance,
            credential_id: input.credential_id,
        },
    )
    .await?;
    let redirect = Redirect::to("/erp/juridico/certificados");
    if outcome.accepted {
        let proto = outcome.protocol_number.as_deref().unwrap_or("—");
        return Ok(redirect.with(
            "status",
            format!("[AMBIENTE DE HOMOLOGAÇÃO — TESTE] Resposta recebida (protocolo de teste {proto}). Nenhum processo real foi alterado."),
        ));
    }
    let code = outcome.error_code.as_deref().unwrap_or("erro_desconhecido");
    Ok(redirect.with(
        "warning",
        format!("[AMBIENTE DE HOMOLOGAÇÃO — TESTE] Envio de teste não concluído ({code}). Nenhum processo real foi alterado."),
    ))
}

pub async fn revoke(
    Authenticated(user): Authenticated<User>,
    Params(credential_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    credentials::revoke_and_purge(ctx.firm.id, credential_id, &user).await?;
    Ok(Redirect::to("/erp/juridico/certificados").with(
        "status",
        "Certificado revogado e material criptográfico eliminado imediatamente.",
    ))
}

async fn load_credentials(firm_id: i64, user_id: i64, is_admin: bool) -> laravel::Result<Vec<FilingCredential>> {
    let mut cond = FilingCredential::firm_id.eq(firm_id);
    if !is_admin {
        cond &= FilingCredential::user_id.eq(user_id);
    }
    FilingCredential::query()
        .filter(cond)
        .order_by(FilingCredential::created_at.desc())
        .order_by(FilingCredential::id.desc())
        .limit(100)
        .get()
        .await
}

async fn load_usage_logs(firm_id: i64, user_id: i64, is_admin: bool) -> laravel::Result<Vec<CertificateUsageLog>> {
    let mut cond = CertificateUsageLog::firm_id.eq(firm_id);
    if !is_admin {
        cond &= CertificateUsageLog::user_id.eq(Some(user_id));
    }
    CertificateUsageLog::query()
        .filter(cond)
        .order_by(CertificateUsageLog::created_at.desc())
        .order_by(CertificateUsageLog::id.desc())
        .limit(50)
        .get()
        .await
}

async fn load_names(creds: &[FilingCredential], logs: &[CertificateUsageLog]) -> laravel::Result<HashMap<i64, String>> {
    let mut ids: Vec<i64> = creds
        .iter()
        .map(|c| c.user_id)
        .chain(logs.iter().filter_map(|l| l.user_id))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let users = User::query().filter(User::id.is_in(ids)).get().await?;
    Ok(users.into_iter().map(|u| (u.id, u.name)).collect())
}

fn map_credentials(
    rows: Vec<FilingCredential>,
    names: &HashMap<i64, String>,
    actor_id: i64,
    is_admin: bool,
) -> Vec<CredentialView> {
    rows.into_iter()
        .map(|c| CredentialView {
            id: c.id,
            user_id: c.user_id,
            owner_name: names.get(&c.user_id).cloned(),
            kind_label: kind_label(&c.kind),
            kind: c.kind,
            provider_label: provider_label(&c.provider),
            provider: c.provider,
            label: c.label,
            subject_cn: c.subject_cn,
            oab_masked: c.oab_masked,
            issuer_cn: c.issuer_cn,
            serial_number: c.serial_number,
            expires_at: c.expires_at,
            status_label: status_label(&c.status),
            status: c.status,
            consented_at: c.consented_at,
            consent_version: c.consent_version,
            revoked_at: c.revoked_at,
            can_revoke: c.user_id == actor_id || is_admin,
            created_at: c.created_at,
        })
        .collect()
}

fn map_usage_logs(rows: Vec<CertificateUsageLog>, names: &HashMap<i64, String>) -> Vec<UsageLogView> {
    rows.into_iter()
        .map(|l| {
            let known = l.user_id.and_then(|id| names.get(&id).cloned());
            let actor_label = known.or_else(|| l.actor_pseudonym.as_deref().map(readable_name));
            UsageLogView {
                id: l.id,
                credential_id: l.credential_id,
                user_id: l.user_id,
                actor_label,
                filing_package_id: l.filing_package_id,
                action_label: action_label(&l.action),
                action: l.action,
                outcome: l.outcome,
                court_code: l.court_code,
                created_at: l.created_at,
            }
        })
        .collect()
}

fn parse_optional_timestamp(raw: Option<&str>) -> laravel::Result<Option<Timestamp>> {
    let Some(trimmed) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if let Ok(ts) = trimmed.parse::<Timestamp>() {
        return Ok(Some(ts));
    }
    parse_local_timestamp(trimmed)
        .map(Some)
        .ok_or_else(|| invalid("expires_at", "Informe uma data de validade válida."))
}
