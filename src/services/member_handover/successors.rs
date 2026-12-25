//! Who may take the work of a member over.

use laravel::db;
use serde::Serialize;

use super::WorkKind;
use crate::models::deadline_workflow::MANAGE_PERMISSION;
use crate::models::{FirmUser, VIEW_CASES_PERMISSION};

/// Profiles that may be responsible for an opportunity (EOAB Art. 1º II); the database clears any other.
const LAWYER_PROFILES: [&str; 2] = ["Administrator", "AutonomousLawyer"];

/// An active member, and the kinds of work that the profile allows.
#[derive(Clone, Debug, Serialize)]
pub struct Successor {
    pub user_id: i64,
    #[serde(skip)]
    pub membership_id: i64,
    pub name: String,
    pub kinds: Vec<WorkKind>,
}

impl Successor {
    pub fn may_take(&self, kind: WorkKind) -> bool {
        self.kinds.contains(&kind)
    }
}

/// The active members of the firm other than `member`, by name.
pub async fn successors(member: &FirmUser) -> laravel::Result<Vec<Successor>> {
    let rows = db::query!(
        "SELECT fu.user_id, fu.id, u.name, p.name, 2 = (
             SELECT count(DISTINCT k.key) FROM profile_permission pp JOIN permissions k ON k.id = pp.permission_id
             WHERE pp.profile_id = fu.profile_id AND k.key IN ({MANAGE_PERMISSION}, {VIEW_CASES_PERMISSION})
         )
         FROM firm_user fu
         JOIN users u ON u.id = fu.user_id
         JOIN profiles p ON p.id = fu.profile_id
         WHERE fu.firm_id = {member.firm_id} AND fu.id <> {member.id}
           AND fu.active = true AND fu.status = 'ativo' AND fu.removed_at IS NULL
         ORDER BY u.name, fu.id"
    )
    .select_as::<(i64, i64, String, String, bool)>()
    .await?;
    let successor =
        |(user_id, membership_id, name, profile, manages_cases): (i64, i64, String, String, bool)| Successor {
            user_id,
            membership_id,
            name,
            kinds: allowed_kinds(&profile, manages_cases),
        };
    Ok(rows.into_iter().map(successor).collect())
}

/// The same rules as the pages where this work is assigned one by one; for a deadline, `deadline_assignees::can_take`
/// without its look at the case, which `ensure_access` takes.
fn allowed_kinds(profile: &str, manages_cases: bool) -> Vec<WorkKind> {
    let allowed = |kind: &WorkKind| match kind {
        WorkKind::Cases | WorkKind::Deadlines => manages_cases,
        WorkKind::Opportunities => LAWYER_PROFILES.contains(&profile),
        WorkKind::Tasks | WorkKind::Agenda | WorkKind::Obligations | WorkKind::Messages => true,
    };
    WorkKind::ALL.into_iter().filter(allowed).collect()
}
