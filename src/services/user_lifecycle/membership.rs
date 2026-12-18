use laravel::db;
use laravel::str;
use serde_json::json;

use super::{ensure_not_last_active_admin, field_error, member_error, revoke_member_access};
use crate::models::profile::{MEMBER_STATUS_ACTIVE, MEMBER_STATUS_REMOVED, MEMBER_STATUS_SUSPENDED};
use crate::models::{FirmUser, record_activity};
use crate::services::crm_funnel;

pub async fn suspend_member(
    firm_id: i64,
    actor_user_id: i64,
    member_id: i64,
    expected_revision: i64,
    reason: &str,
) -> laravel::Result<()> {
    let trimmed_reason = reason.trim();
    if trimmed_reason.is_empty() {
        return Err(field_error("reason", "Informe o motivo da suspensão."));
    }

    let ids = ((firm_id, member_id), (actor_user_id, expected_revision));
    let target_user_id = db::transaction(async |tx| suspend_in_tx(tx, ids, trimmed_reason).await).await?;

    revoke_member_access(firm_id, target_user_id).await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "firm_user.suspended",
        Some("User"),
        Some(target_user_id),
        json!({
            "membership_id": member_id,
            "reason": trimmed_reason,
        }),
    )
    .await?;

    Ok(())
}

async fn suspend_in_tx(
    tx: &mut db::Transaction<'_>,
    ((firm_id, member_id), (actor_user_id, expected_revision)): ((i64, i64), (i64, i64)),
    trimmed_reason: &str,
) -> laravel::Result<i64> {
    crm_funnel::lock_funnel(tx, firm_id).await?;
    let Some(membership) = tx
        .query("SELECT * FROM firm_user WHERE id = $1 AND firm_id = $2 FOR UPDATE")
        .bind(member_id)
        .bind(firm_id)
        .select_one_as::<FirmUser>()
        .await?
    else {
        return Err(laravel::abort(404));
    };
    ensure_suspendable(&membership, actor_user_id)?;
    ensure_not_last_active_admin(firm_id, &membership).await?;
    suspend_row((firm_id, member_id), (actor_user_id, expected_revision), trimmed_reason).await?;
    Ok(membership.user_id)
}

fn ensure_suspendable(membership: &FirmUser, actor_user_id: i64) -> laravel::Result<()> {
    if membership.removed_at.is_some() || membership.status == MEMBER_STATUS_REMOVED {
        return Err(member_error("Este membro já foi removido do escritório."));
    }
    if membership.user_id == actor_user_id {
        return Err(member_error("Você não pode suspender a si mesmo do escritório."));
    }
    if membership.status != MEMBER_STATUS_ACTIVE {
        return Err(member_error("Apenas membros ativos podem ser suspensos."));
    }
    Ok(())
}

async fn suspend_row(
    (firm_id, member_id): (i64, i64),
    (actor_user_id, expected_revision): (i64, i64),
    trimmed_reason: &str,
) -> laravel::Result<()> {
    let now = laravel::now();
    let updated_id = db::query!(
        "UPDATE firm_user
             SET active = false, status = {MEMBER_STATUS_SUSPENDED},
                 suspended_at = {now}, suspended_by_user_id = {actor_user_id},
                 suspension_reason = {trimmed_reason}, revision = revision + 1, updated_at = {now}
             WHERE id = {member_id} AND firm_id = {firm_id}
               AND status = {MEMBER_STATUS_ACTIVE} AND removed_at IS NULL
               AND revision = {expected_revision}
             RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    updated_id.map(|_| ()).ok_or_else(changed_in_another_tab)
}

fn changed_in_another_tab() -> laravel::Error {
    member_error("Os dados deste membro foram alterados em outra aba. Atualize a página e tente novamente.")
}

pub async fn reactivate_member(
    firm_id: i64,
    actor_user_id: i64,
    member_id: i64,
    expected_revision: i64,
) -> laravel::Result<()> {
    let Some(membership) = FirmUser::query()
        .filter(FirmUser::id.eq(member_id) & FirmUser::firm_id.eq(firm_id))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    if membership.removed_at.is_some() || membership.status == MEMBER_STATUS_REMOVED {
        return Err(member_error("Membros removidos não podem ser reativados."));
    }
    if membership.status != MEMBER_STATUS_SUSPENDED {
        return Err(member_error("Apenas membros suspensos podem ser reativados."));
    }

    reactivate_row((firm_id, member_id), expected_revision).await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "firm_user.reactivated",
        Some("User"),
        Some(membership.user_id),
        json!({
            "membership_id": membership.id,
        }),
    )
    .await?;

    Ok(())
}

async fn reactivate_row((firm_id, member_id): (i64, i64), expected_revision: i64) -> laravel::Result<()> {
    let now = laravel::now();
    let updated_id = db::query!(
        "UPDATE firm_user
         SET active = true, status = {MEMBER_STATUS_ACTIVE},
             suspended_at = NULL, suspended_by_user_id = NULL, suspension_reason = NULL,
             revision = revision + 1, updated_at = {now}
         WHERE id = {member_id} AND firm_id = {firm_id}
           AND status = {MEMBER_STATUS_SUSPENDED} AND removed_at IS NULL
           AND revision = {expected_revision}
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    updated_id.map(|_| ()).ok_or_else(changed_in_another_tab)
}
