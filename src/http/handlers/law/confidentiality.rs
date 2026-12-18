//! Data for the dossier's "Sigilo e credenciais" panel (#28, #99): the sealed case's allow-list, its strict
//! secrecy setting and view log, and the case's court credentials. Only built for a case the user may see
//! (`LegalCase::find_visible`).

use laravel::time::{Timestamp, civil};
use serde::Serialize;

use crate::models::confidentiality::{ConfidentialAccessLog, ConfidentialAccessRow};
use crate::models::court_credential::{CourtCredential, CourtCredentialPolicy};
use crate::models::sealed_case_view::ViewLogRow;
use crate::models::{
    BreakGlassRequest, CaseMember, CaseMemberPolicy, ConfidentialAccessLogPolicy, FirmUser, LEVEL_CONFIDENCIAL,
    LegalCase, LegalCasePolicy, SealedCaseView, SealedCaseViewPolicy, User,
};
use crate::services::retention;

#[derive(Serialize)]
pub struct Confidentiality {
    is_sealed: bool,
    confidentiality_level: String,
    /// Sigilo estrito (#99): only the allow-list sees the case, partners included.
    strict_seal: bool,
    /// The user may turn strict secrecy on or off (`LegalCasePolicy::manage_strict_seal`).
    can_manage_strict: bool,
    /// The user holds `law.cases.sealed.manage` but is not on the allow-list, so can't turn strict secrecy on.
    strict_needs_membership: bool,
    /// Latest views of the sealed case (newest first, ids resolved to names). Empty for an unsealed case.
    views: Vec<ViewLogRow>,
    /// Latest confidential access logs (#74).
    confidential_views: Vec<ConfidentialAccessRow>,
    /// Pending break-glass requests for this case (empty if sealed).
    break_glass_requests: Vec<BreakGlassCaseRow>,
    can_manage_members: bool,
    members: Vec<MemberRow>,
    /// Active firm members not yet on the allow-list; only filled for users who may manage it.
    candidates: Vec<PersonOption>,
    can_view_credentials: bool,
    can_manage_credentials: bool,
    credentials: Vec<CredentialRow>,
    /// Lifting the secrecy (#105, #81 F6): the decision's date, once recorded. The decision text is never sent.
    secrecy_lifted_on: Option<civil::Date>,
    /// The user may record the lifting and release the case (`LegalCasePolicy::lift_secrecy`).
    can_lift_secrecy: bool,
    /// The user may register a data subject's erasure request (`law.erasure_requests.manage`).
    can_handle_erasure: bool,
    /// Last day of the case's 5-year retention period, once it was finally archived (`services::retention`).
    retention_until: Option<civil::Date>,
}

#[derive(Serialize)]
struct BreakGlassCaseRow {
    id: i64,
    requester_name: String,
    justification: String,
    status: String,
    expires_at: Option<Timestamp>,
    revision: i64,
    created_at: Timestamp,
}

#[derive(Serialize)]
struct MemberRow {
    user_id: i64,
    name: String,
    added_at: Timestamp,
}

#[derive(Serialize)]
struct PersonOption {
    id: i64,
    name: String,
}

/// A credential's public label. Login, password and notes are only ever sent by the reveal endpoint.
#[derive(Serialize)]
pub struct CredentialRow {
    pub id: i64,
    pub portal_name: String,
    pub court_ref: Option<String>,
}

pub async fn for_case(user: &User, legal_case: &LegalCase) -> laravel::Result<Confidentiality> {
    let can_manage_members = legal_case.is_sealed && CaseMemberPolicy::manage(user, legal_case).await;
    let can_manage_strict = LegalCasePolicy::manage_strict_seal(user, legal_case).await;
    let strict_needs_membership = needs_membership_for_strict(user, legal_case, can_manage_strict).await?;
    let (confidential_views, break_glass_requests) = if is_confidential_open_case(legal_case) {
        confidential_access(user, legal_case).await?
    } else {
        (Vec::new(), Vec::new())
    };
    let sealed = if legal_case.is_sealed {
        sealed_panel(user, legal_case, can_manage_members).await?
    } else {
        SealedPanel::default()
    };
    let can_view_credentials = CourtCredentialPolicy::view_any(user, legal_case.firm_id).await;
    let credentials = if can_view_credentials {
        credential_rows(legal_case).await?
    } else {
        Vec::new()
    };

    Ok(Confidentiality {
        is_sealed: legal_case.is_sealed,
        confidentiality_level: legal_case.effective_confidentiality_level().to_string(),
        strict_seal: legal_case.strict_seal,
        can_manage_strict,
        strict_needs_membership,
        views: sealed.views,
        confidential_views,
        break_glass_requests,
        can_manage_members,
        members: sealed.members,
        candidates: sealed.candidates,
        can_view_credentials,
        can_manage_credentials: CourtCredentialPolicy::create(user, legal_case.firm_id).await,
        credentials,
        secrecy_lifted_on: legal_case.secrecy_lifted_on,
        can_lift_secrecy: LegalCasePolicy::lift_secrecy(user, legal_case).await,
        can_handle_erasure: LegalCasePolicy::handle_erasure_request(user, legal_case).await,
        retention_until: retention::archived_on(legal_case).map(retention::retention_ends_on),
    })
}

async fn needs_membership_for_strict(
    user: &User,
    legal_case: &LegalCase,
    can_manage_strict: bool,
) -> laravel::Result<bool> {
    Ok(legal_case.is_sealed
        && !can_manage_strict
        && LegalCasePolicy::manage_sealed(user, legal_case.firm_id).await
        && !CaseMember::is_member(legal_case.id, user.id).await?)
}

fn is_confidential_open_case(legal_case: &LegalCase) -> bool {
    !legal_case.is_sealed && legal_case.confidentiality_level == LEVEL_CONFIDENCIAL
}

/// Access logs (when the user may see them) and break-glass requests of a confidential case.
async fn confidential_access(
    user: &User,
    legal_case: &LegalCase,
) -> laravel::Result<(Vec<ConfidentialAccessRow>, Vec<BreakGlassCaseRow>)> {
    let mut confidential_views = Vec::new();
    if ConfidentialAccessLogPolicy::view_for_case(user, legal_case).await {
        confidential_views = ConfidentialAccessLog::latest_for_case(legal_case.firm_id, legal_case.id).await?;
    }
    let bg_rows = BreakGlassRequest::query()
        .filter(BreakGlassRequest::firm_id.eq(legal_case.firm_id) & BreakGlassRequest::legal_case_id.eq(legal_case.id))
        .order_by(BreakGlassRequest::id.desc())
        .limit(20)
        .get()
        .await?;
    let mut break_glass_requests = Vec::with_capacity(bg_rows.len());
    for bg in bg_rows {
        let requester_name = User::find(bg.requester_user_id)
            .await?
            .map(|u| u.name)
            .unwrap_or_else(|| "Usuário".to_string());
        break_glass_requests.push(BreakGlassCaseRow {
            id: bg.id,
            requester_name,
            justification: bg.justification_encrypted.as_str().to_string(),
            status: bg.status,
            expires_at: bg.expires_at,
            revision: bg.revision,
            created_at: bg.created_at,
        });
    }
    Ok((confidential_views, break_glass_requests))
}

/// The view log, allow-list and candidates of a sealed case.
#[derive(Default)]
struct SealedPanel {
    views: Vec<ViewLogRow>,
    members: Vec<MemberRow>,
    candidates: Vec<PersonOption>,
}

async fn sealed_panel(user: &User, legal_case: &LegalCase, can_manage_members: bool) -> laravel::Result<SealedPanel> {
    let mut panel = SealedPanel::default();
    if SealedCaseViewPolicy::view_for_case(user, legal_case).await {
        panel.views = SealedCaseView::latest_for(legal_case).await?;
    }
    let rows = CaseMember::for_case(legal_case.id).await?;
    for row in &rows {
        if let Some(member) = User::find(row.user_id).await? {
            panel.members.push(MemberRow {
                user_id: member.id,
                name: member.name,
                added_at: row.created_at,
            });
        }
    }
    if can_manage_members {
        panel.candidates = member_candidates(legal_case, &rows).await?;
    }
    Ok(panel)
}

/// Active firm members not yet on the allow-list, sorted by name.
async fn member_candidates(legal_case: &LegalCase, members: &[CaseMember]) -> laravel::Result<Vec<PersonOption>> {
    let active = FirmUser::query()
        .filter(FirmUser::firm_id.eq(legal_case.firm_id) & FirmUser::active.eq(true))
        .get()
        .await?;
    let mut candidates = Vec::new();
    for membership in active {
        if members.iter().any(|r| r.user_id == membership.user_id) {
            continue;
        }
        if let Some(person) = User::find(membership.user_id).await? {
            candidates.push(PersonOption {
                id: person.id,
                name: person.name,
            });
        }
    }
    candidates.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(candidates)
}

async fn credential_rows(legal_case: &LegalCase) -> laravel::Result<Vec<CredentialRow>> {
    let credentials = CourtCredential::query()
        .filter(CourtCredential::firm_id.eq(legal_case.firm_id) & CourtCredential::legal_case_id.eq(legal_case.id))
        .order_by(CourtCredential::portal_name.asc())
        .get()
        .await?;
    Ok(credentials
        .into_iter()
        .map(|c| CredentialRow {
            id: c.id,
            portal_name: c.portal_name,
            court_ref: c.court_ref,
        })
        .collect())
}
