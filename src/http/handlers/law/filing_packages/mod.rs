//! Assisted court-filing HTTP handlers (#212, ADR 0079).

use std::collections::HashMap;

use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::filing_package::{
    ATTACHMENT_ROLES, PACKAGE_STATUSES, PETITION_KINDS, attachment_role_label, petition_kind_label, status_label,
};
use crate::models::{FilingPackage, Firm, LegalCase, User};
use crate::services::court_filing::checklist::profile_for_code;
use crate::services::court_filing::{ChannelCapabilitySource, FilingTarget, runnable_channels_for_package};

mod attempts;
mod read;
mod submit_response;
mod write;

pub use read::{index, show};
pub use write::{
    attach, cancel, confirm, confirm_court_check, detach, double_check, preflight, store, submit, submit_bot,
};

#[derive(Serialize)]
pub struct OptionItem {
    pub value: &'static str,
    pub label: &'static str,
}

#[derive(Serialize)]
pub struct PackageSummaryRow {
    pub id: i64,
    pub legal_case_id: i64,
    pub case_title: String,
    pub case_is_sealed: bool,
    pub deadline_id: Option<i64>,
    pub title: String,
    pub cnj_number: String,
    pub court_code: String,
    pub court_system: String,
    pub court_label: &'static str,
    pub petition_kind: String,
    pub petition_kind_label: &'static str,
    pub status: String,
    pub status_label: &'static str,
    pub preflight_passed: bool,
    pub double_check_required: bool,
    pub double_checked_at: Option<Timestamp>,
    pub confirmed_at: Option<Timestamp>,
    pub filed_at: Option<Timestamp>,
    pub protocol_number: Option<String>,
    pub protocol_unconfirmed: bool,
    pub revision: i64,
    pub updated_at: Timestamp,
}

#[derive(Serialize)]
pub struct DossierPackageSummary {
    pub id: i64,
    pub title: String,
    pub petition_kind: String,
    pub petition_kind_label: &'static str,
    pub court_code: String,
    pub court_system: String,
    pub status: String,
    pub status_label: &'static str,
    pub preflight_passed: bool,
    pub double_check_required: bool,
    pub protocol_number: Option<String>,
    pub protocol_unconfirmed: bool,
    pub filed_at: Option<Timestamp>,
    pub updated_at: Timestamp,
}

/// Compact assisted-filing list shown inside `Erp/Law/Cases/Show`.
pub async fn dossier_section(_user: &User, legal_case: &LegalCase) -> laravel::Result<Vec<DossierPackageSummary>> {
    let packages = FilingPackage::query()
        .filter(FilingPackage::firm_id.eq(legal_case.firm_id) & FilingPackage::legal_case_id.eq(legal_case.id))
        .order_by(FilingPackage::updated_at.desc())
        .order_by(FilingPackage::id.desc())
        .limit(20)
        .get()
        .await?;
    packages.into_iter().map(to_dossier_summary).collect()
}

fn to_dossier_summary(pkg: FilingPackage) -> laravel::Result<DossierPackageSummary> {
    let meta = pkg.resolved_metadata()?;
    let protocol_number = pkg.protocol_number_text();
    Ok(DossierPackageSummary {
        id: pkg.id,
        title: meta.title,
        petition_kind_label: petition_kind_label(&pkg.petition_kind),
        petition_kind: pkg.petition_kind,
        court_code: pkg.court_code,
        court_system: pkg.court_system,
        status_label: status_label(&pkg.status),
        status: pkg.status,
        preflight_passed: pkg.preflight_passed,
        double_check_required: pkg.double_check_required,
        protocol_number,
        protocol_unconfirmed: pkg.protocol_unconfirmed,
        filed_at: pkg.filed_at,
        updated_at: pkg.updated_at,
    })
}

pub(super) fn petition_kind_options() -> Vec<OptionItem> {
    PETITION_KINDS
        .iter()
        .map(|&value| OptionItem {
            value,
            label: petition_kind_label(value),
        })
        .collect()
}

pub(super) fn attachment_role_options() -> Vec<OptionItem> {
    ATTACHMENT_ROLES
        .iter()
        .map(|&value| OptionItem {
            value,
            label: attachment_role_label(value),
        })
        .collect()
}

pub(super) fn status_options() -> Vec<OptionItem> {
    PACKAGE_STATUSES
        .iter()
        .map(|&value| OptionItem {
            value,
            label: status_label(value),
        })
        .collect()
}

pub(super) fn summary_row(
    pkg: FilingPackage,
    case_map: &HashMap<i64, (String, bool)>,
) -> laravel::Result<PackageSummaryRow> {
    let meta = pkg.resolved_metadata()?;
    let protocol_number = pkg.protocol_number_text();
    let profile = profile_for_code(&pkg.court_code);
    let (case_title, case_is_sealed) = case_map
        .get(&pkg.legal_case_id)
        .cloned()
        .unwrap_or_else(|| (String::new(), false));
    Ok(PackageSummaryRow {
        id: pkg.id,
        legal_case_id: pkg.legal_case_id,
        case_title,
        case_is_sealed,
        deadline_id: pkg.deadline_id,
        title: meta.title,
        cnj_number: meta.cnj_number,
        court_code: pkg.court_code,
        court_system: pkg.court_system,
        court_label: profile.court_label,
        petition_kind_label: petition_kind_label(&pkg.petition_kind),
        petition_kind: pkg.petition_kind,
        status_label: status_label(&pkg.status),
        status: pkg.status,
        preflight_passed: pkg.preflight_passed,
        double_check_required: pkg.double_check_required,
        double_checked_at: pkg.double_checked_at,
        confirmed_at: pkg.confirmed_at,
        filed_at: pkg.filed_at,
        protocol_number,
        protocol_unconfirmed: pkg.protocol_unconfirmed,
        revision: pkg.revision,
        updated_at: pkg.updated_at,
    })
}

pub(super) async fn load_user_names(ids: impl IntoIterator<Item = i64>) -> laravel::Result<HashMap<i64, String>> {
    let mut unique: Vec<i64> = ids.into_iter().collect();
    unique.sort_unstable();
    unique.dedup();
    if unique.is_empty() {
        return Ok(HashMap::new());
    }
    let users = User::query().filter(User::id.is_in(unique)).get().await?;
    Ok(users.into_iter().map(|u| (u.id, u.name)).collect())
}

pub(super) fn receipt_download_url(pkg: &FilingPackage) -> Option<String> {
    if let (Some(deadline_id), Some(proof_id)) = (pkg.deadline_id, pkg.filing_proof_id) {
        return Some(format!("/erp/juridico/prazos/{deadline_id}/comprovantes/{proof_id}"));
    }
    pkg.receipt_vault_document_id
        .map(|doc_id| format!("/erp/juridico/documentos/arquivos/{doc_id}"))
}

#[derive(Serialize)]
pub(super) struct ActorCredentialOption {
    pub id: i64,
    pub kind: String,
    pub provider: String,
    pub label: String,
    pub subject_cn: String,
    pub expires_at: Option<Timestamp>,
}

#[derive(Serialize)]
pub(super) struct BotFilingView {
    pub available_channels: Vec<&'static str>,
    pub cloud_a3_available: bool,
    pub actor_credentials: Vec<ActorCredentialOption>,
    pub preferred_channel: Option<&'static str>,
    pub unavailable_reason: Option<&'static str>,
}

pub(super) async fn load_bot_filing(
    firm: &Firm,
    user_id: i64,
    package: &FilingPackage,
    legal_case: &LegalCase,
    caps: &dyn ChannelCapabilitySource,
) -> laravel::Result<BotFilingView> {
    let target = FilingTarget::from_package_and_case(package, legal_case);
    let availability = runnable_channels_for_package(&target, firm, user_id, caps).await?;
    let actor_credentials = availability
        .runnable_credentials
        .into_iter()
        .map(|c| ActorCredentialOption {
            id: c.id,
            kind: c.kind,
            provider: c.provider,
            label: c.label,
            subject_cn: c.subject_cn,
            expires_at: c.expires_at,
        })
        .collect();
    let preferred_channel = availability.channels.first().copied();
    Ok(BotFilingView {
        available_channels: availability.channels,
        cloud_a3_available: availability.cloud_a3_available,
        actor_credentials,
        preferred_channel,
        unavailable_reason: availability.unavailable_reason,
    })
}
