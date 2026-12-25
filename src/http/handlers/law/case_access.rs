//! Data for the panel "Quem pode ver" of a case that is not sealed (#519, ADR 0064). It answers the same question as
//! `LegalCase::visible_to`. A sealed case has its own panel (`law::confidentiality`).

use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::legal_case::ALL_CASES_PERMISSION;
use crate::models::{
    CONFIDENTIAL_VIEW_ALL_PERMISSION, CaseMember, FirmUser, LEVEL_CONFIDENCIAL, LegalCase, LegalCasePolicy, User,
    VIEW_CASES_PERMISSION,
};

#[derive(Serialize)]
pub struct CaseAccess {
    /// `normal` or `confidencial`.
    level: String,
    can_manage: bool,
    /// The people below, for a confidential case. A normal one is open to everybody who sees cases, and has none.
    people: Vec<AccessRow>,
    /// Whom the person may add to the team.
    candidates: Vec<PersonOption>,
}

#[derive(Serialize)]
struct AccessRow {
    user_id: i64,
    name: String,
    /// `responsible`, `member`, `sees_all` (their profile opens every case) or `emergency` (break-glass).
    reason: &'static str,
    /// When the emergency access ends.
    until: Option<Timestamp>,
}

#[derive(Serialize)]
struct PersonOption {
    id: i64,
    name: String,
}

pub async fn for_case(user: &User, legal_case: &LegalCase) -> laravel::Result<Option<CaseAccess>> {
    if legal_case.is_sealed {
        return Ok(None);
    }
    let can_manage = LegalCasePolicy::manage_access(user, legal_case).await;
    let mut access = CaseAccess {
        level: legal_case.confidentiality_level.clone(),
        can_manage,
        people: Vec::new(),
        candidates: Vec::new(),
    };
    if legal_case.confidentiality_level != LEVEL_CONFIDENCIAL {
        return Ok(Some(access));
    }
    access.people = people(legal_case).await?;
    if can_manage {
        let on_team = |id: i64| {
            let mut people = access.people.iter();
            people.any(|row| row.user_id == id && row.reason != "emergency" && row.reason != "sees_all")
        };
        let known = FirmUser::active_with_permission(legal_case.firm_id, VIEW_CASES_PERMISSION).await?;
        access.candidates = known
            .into_iter()
            .filter(|(id, _)| !on_team(*id))
            .map(|(id, name)| PersonOption { id, name })
            .collect();
    }
    Ok(Some(access))
}

/// Everybody who sees the confidential case, each once, with the strongest reason first.
async fn people(legal_case: &LegalCase) -> laravel::Result<Vec<AccessRow>> {
    let mut rows: Vec<AccessRow> = Vec::new();
    let mut add = |user_id: i64, name: String, reason: &'static str, until: Option<Timestamp>| {
        if rows.iter().all(|row| row.user_id != user_id) {
            rows.push(AccessRow {
                user_id,
                name,
                reason,
                until,
            });
        }
    };
    if let Some(id) = legal_case.responsible_user_id
        && let Some(person) = User::find(id).await?
    {
        add(id, person.name, "responsible", None);
    }
    for member in CaseMember::for_case(legal_case.id).await? {
        if let Some(person) = User::find(member.user_id).await? {
            add(person.id, person.name, "member", None);
        }
    }
    for permission in [ALL_CASES_PERMISSION, CONFIDENTIAL_VIEW_ALL_PERMISSION] {
        for (id, name) in FirmUser::active_with_permission(legal_case.firm_id, permission).await? {
            add(id, name, "sees_all", None);
        }
    }
    for (id, name, until) in emergency_access(legal_case).await? {
        add(id, name, "emergency", Some(until));
    }
    Ok(rows)
}

async fn emergency_access(legal_case: &LegalCase) -> laravel::Result<Vec<(i64, String, Timestamp)>> {
    let (firm_id, case_id) = (legal_case.firm_id, legal_case.id);
    db::query!(
        "SELECT u.id, u.name, max(b.expires_at) FROM break_glass_requests b
         JOIN users u ON u.id = b.requester_user_id
         WHERE b.firm_id = {firm_id} AND b.legal_case_id = {case_id}
           AND b.status = 'approved' AND b.expires_at > now()
         GROUP BY u.id, u.name ORDER BY u.name, u.id"
    )
    .select_as::<(i64, String, Timestamp)>()
    .await
}
