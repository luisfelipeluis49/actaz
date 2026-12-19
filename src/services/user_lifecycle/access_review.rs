use laravel::model::create;
use laravel::prelude::ToSpan;
use laravel::str;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::json;

use super::DORMANT_DAYS;
use crate::models::profile::MEMBER_STATUS_ACTIVE;
use crate::models::{AccessReview, FirmUser, Profile, User, record_activity};
use crate::services::sod;

#[derive(Clone, Debug, Serialize)]
pub struct AccessReviewMemberRow {
    pub membership_id: i64,
    pub user_id: i64,
    pub name: String,
    pub email: String,
    pub status: String,
    pub profile_name: String,
    pub profile_label: String,
    pub permissions: Vec<String>,
    pub last_accessed_at: Option<String>,
    pub is_dormant: bool,
    pub is_over_privileged: bool,
    pub over_privileged_reasons: Vec<String>,
    pub sod_conflicts: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AccessReviewReport {
    pub members: Vec<AccessReviewMemberRow>,
    pub dormant_count: i32,
    pub over_privileged_count: i32,
    pub dormant_days_threshold: i64,
}

pub async fn build_access_review(firm_id: i64) -> laravel::Result<AccessReviewReport> {
    let now = laravel::now();
    let dormant_cutoff: Timestamp = now.checked_sub(DORMANT_DAYS.days())?.into();

    let memberships = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_id))
        .order_by(FirmUser::id.asc())
        .get()
        .await?;

    let profiles = Profile::query().order_by(Profile::id.asc()).get().await?;
    let mut rows = Vec::with_capacity(memberships.len());
    let mut dormant_count = 0i32;
    let mut over_privileged_count = 0i32;

    for membership in memberships {
        let row = review_row(membership, &profiles, dormant_cutoff).await?;
        dormant_count += i32::from(row.is_dormant);
        over_privileged_count += i32::from(row.is_over_privileged);
        rows.push(row);
    }

    Ok(AccessReviewReport {
        members: rows,
        dormant_count,
        over_privileged_count,
        dormant_days_threshold: DORMANT_DAYS,
    })
}

async fn review_row(
    membership: FirmUser,
    profiles: &[Profile],
    dormant_cutoff: Timestamp,
) -> laravel::Result<AccessReviewMemberRow> {
    let user = User::find_or_fail(membership.user_id).await?;
    let profile = profiles.iter().find(|p| p.id == membership.profile_id);
    let profile_name = profile.map(|p| p.name.clone()).unwrap_or_default();
    let profile_label = profile.map(|p| p.label_pt.clone()).unwrap_or_else(|| "—".to_string());
    let permissions = membership.permission_keys().await?;
    let conflicts = sod::profile_permission_conflicts(&permissions);
    let sod_conflicts: Vec<String> = conflicts.iter().map(|c| c.title_pt.to_string()).collect();

    let activity_anchor = membership
        .last_accessed_at
        .or(membership.accepted_at)
        .unwrap_or(membership.created_at);
    let is_dormant = membership.status == MEMBER_STATUS_ACTIVE && activity_anchor < dormant_cutoff;

    let over_privileged_reasons = over_privileged_reasons(&membership.status, &profile_name, sod_conflicts.len());
    Ok(AccessReviewMemberRow {
        membership_id: membership.id,
        user_id: user.id,
        name: user.name,
        email: user.email,
        status: membership.status,
        profile_name,
        profile_label,
        permissions,
        last_accessed_at: membership.last_accessed_at.map(|ts| ts.to_string()),
        is_dormant,
        is_over_privileged: !over_privileged_reasons.is_empty(),
        over_privileged_reasons,
        sod_conflicts,
    })
}

fn over_privileged_reasons(status: &str, profile_name: &str, sod_conflict_count: usize) -> Vec<String> {
    let mut reasons = Vec::new();
    if status == MEMBER_STATUS_ACTIVE {
        if profile_name == "Administrator" {
            reasons.push("Perfil Administrador com acesso irrestrito".to_string());
        }
        if sod_conflict_count > 0 {
            reasons.push(format!("Acumula funções conflitantes (SoD): {sod_conflict_count}"));
        }
    }
    reasons
}

pub async fn confirm_access_review(
    firm_id: i64,
    actor_user_id: i64,
    notes: Option<&str>,
) -> laravel::Result<AccessReview> {
    let report = build_access_review(firm_id).await?;
    let now = laravel::now();
    let trimmed_notes = notes.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);

    let review = create!(AccessReview {
        firm_id,
        reviewed_by_user_id: actor_user_id,
        reviewed_at: now,
        member_count: report.members.len() as i32,
        dormant_count: report.dormant_count,
        over_privileged_count: report.over_privileged_count,
        notes: trimmed_notes,
    })
    .await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "access_review.confirmed",
        Some("AccessReview"),
        Some(review.id),
        json!({
            "member_count": review.member_count,
            "dormant_count": review.dormant_count,
            "over_privileged_count": review.over_privileged_count,
        }),
    )
    .await?;

    Ok(review)
}

pub async fn access_review_csv(firm_id: i64) -> laravel::Result<String> {
    let report = build_access_review(firm_id).await?;
    let mut out = String::from(
        "membro_id,usuario_id,nome,email,status,perfil,ultimo_acesso,dormente,privilegio_elevado,conflitos_sod,permissoes\n",
    );
    for row in report.members {
        let last_access = row.last_accessed_at.as_deref().unwrap_or("nunca");
        let conflicts = row.sod_conflicts.join("; ");
        let perms = row.permissions.join("; ");
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{}\n",
            row.membership_id,
            row.user_id,
            csv_cell(&row.name),
            csv_cell(&row.email),
            csv_cell(&row.status),
            csv_cell(&row.profile_label),
            csv_cell(last_access),
            if row.is_dormant { "sim" } else { "nao" },
            if row.is_over_privileged { "sim" } else { "nao" },
            csv_cell(&conflicts),
            csv_cell(&perms),
        ));
    }
    Ok(out)
}

fn csv_cell(value: &str) -> String {
    let safe = if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{value}")
    } else {
        value.to_string()
    };
    let escaped = safe.replace('"', "\"\"");
    format!("\"{escaped}\"")
}
