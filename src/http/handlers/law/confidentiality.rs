//! Data for the dossier's "Sigilo e credenciais" panel (#28, #99): the sealed case's allow-list, its strict
//! secrecy setting and view log, and the case's court credentials. Only built for a case the user may see
//! (`LegalCase::find_visible`).

use laravel::time::{Timestamp, civil};
use serde::Serialize;

use crate::models::court_credential::{CourtCredential, CourtCredentialPolicy};
use crate::models::sealed_case_view::ViewLogRow;
use crate::models::{
    CaseMember, CaseMemberPolicy, FirmUser, LegalCase, LegalCasePolicy, SealedCaseView, SealedCaseViewPolicy, User,
};
use crate::services::retention;

#[derive(Serialize)]
pub struct Confidentiality {
    is_sealed: bool,
    /// Sigilo estrito (#99): only the allow-list sees the case, partners included.
    strict_seal: bool,
    /// The user may turn strict secrecy on or off (`LegalCasePolicy::manage_strict_seal`).
    can_manage_strict: bool,
    /// The user holds `law.cases.sealed.manage` but is not on the allow-list, so can't turn strict secrecy on.
    strict_needs_membership: bool,
    /// Latest views of the sealed case (newest first, ids resolved to names). Empty for an unsealed case.
    views: Vec<ViewLogRow>,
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

    let mut members = Vec::new();
    let mut candidates = Vec::new();
    let mut views = Vec::new();
    let can_manage_strict = LegalCasePolicy::manage_strict_seal(user, legal_case).await;
    let strict_needs_membership = legal_case.is_sealed
        && !can_manage_strict
        && LegalCasePolicy::manage_sealed(user, legal_case.firm_id).await
        && !CaseMember::is_member(legal_case.id, user.id).await?;
    if legal_case.is_sealed {
        if SealedCaseViewPolicy::view_for_case(user, legal_case).await {
            views = SealedCaseView::latest_for(legal_case).await?;
        }
        let rows = CaseMember::for_case(legal_case.id).await?;
        for row in &rows {
            if let Some(member) = User::find(row.user_id).await? {
                members.push(MemberRow {
                    user_id: member.id,
                    name: member.name,
                    added_at: row.created_at,
                });
            }
        }
        if can_manage_members {
            let active = FirmUser::query()
                .filter(FirmUser::firm_id.eq(legal_case.firm_id) & FirmUser::active.eq(true))
                .get()
                .await?;
            for membership in active {
                if rows.iter().any(|r| r.user_id == membership.user_id) {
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
        }
    }

    let can_view_credentials = CourtCredentialPolicy::view_any(user, legal_case.firm_id).await;
    let credentials = if can_view_credentials {
        CourtCredential::query()
            .filter(CourtCredential::firm_id.eq(legal_case.firm_id) & CourtCredential::legal_case_id.eq(legal_case.id))
            .order_by(CourtCredential::portal_name.asc())
            .get()
            .await?
            .into_iter()
            .map(|c| CredentialRow {
                id: c.id,
                portal_name: c.portal_name,
                court_ref: c.court_ref,
            })
            .collect()
    } else {
        Vec::new()
    };

    Ok(Confidentiality {
        is_sealed: legal_case.is_sealed,
        strict_seal: legal_case.strict_seal,
        can_manage_strict,
        strict_needs_membership,
        views,
        can_manage_members,
        members,
        candidates,
        can_view_credentials,
        can_manage_credentials: CourtCredentialPolicy::create(user, legal_case.firm_id).await,
        credentials,
        secrecy_lifted_on: legal_case.secrecy_lifted_on,
        can_lift_secrecy: LegalCasePolicy::lift_secrecy(user, legal_case).await,
        can_handle_erasure: LegalCasePolicy::handle_erasure_request(user, legal_case).await,
        retention_until: retention::archived_on(legal_case).map(retention::retention_ends_on),
    })
}
