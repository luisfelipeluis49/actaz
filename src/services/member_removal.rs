//! Removing a member from a firm (#105, #81 F5 item 7 and I11). ADR 0019, `docs/domain/retention.md`.
//!
//! Removal is a soft delete. The membership is turned off and marked removed, and the person's personal data in
//! the firm's immutable logs is replaced by an opaque `usuario_removido_<uuid>`:
//!
//! - the sealed-case view log gets the pseudonym instead of the user id (the trigger's pseudonymization write);
//! - the activity log keeps its rows and its `user_id`; new `auth.login` entries log `user_id` only, and any
//!   legacy `email` key in metadata is stripped on removal;
//! - once the person has no active membership left, the `users` row itself is pseudonymized (name, e-mail),
//!   its password is scrambled, its sessions are deleted and `deleted_at` is set. Every log and workflow record
//!   (deadline assignments, filing proofs, reviews, publications…) points at that row by id, so it now shows the
//!   pseudonym. Lei 13.709/2018 Art. 13 §4º: pseudonymization is "o tratamento por meio do qual um dado perde a
//!   possibilidade de associação, direta ou indireta, a um indivíduo, senão pelo uso de informação adicional
//!   mantida separadamente pelo controlador em ambiente controlado e seguro".
//!
//! The logs themselves stay for their periods (`services::retention`). The person's court logins
//! (`court_credentials.holder_user_id`) are hard-deleted, their OAB registrations stop being searched, and they
//! leave every allow-list of the firm.

use laravel::db;
use laravel::model::update;
use laravel::str;

use crate::models::profile::MEMBER_STATUS_REMOVED;
use crate::models::{FirmUser, User};
use crate::services::retention::with_erasure;
use crate::services::user_lifecycle;

/// Prefix of every pseudonym (`usuario_removido_<uuid>`).
pub const PSEUDONYM_PREFIX: &str = "usuario_removido_";

/// Domain of a removed user's e-mail (`.invalid` is reserved by RFC 2606 and never delivers).
pub const PSEUDONYM_EMAIL_DOMAIN: &str = "removido.invalid";

/// Counts of one removal, logged as `firm_user.removed`. No personal data.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RemovalReport {
    pub pseudonym: String,
    pub credentials_deleted: u64,
    pub allow_list_entries_removed: u64,
    pub oab_registrations_deactivated: u64,
    pub views_pseudonymized: u64,
    pub activity_entries_pseudonymized: u64,
    /// The `users` row was pseudonymized (no active membership left in any firm).
    pub user_pseudonymized: bool,
}

pub fn new_pseudonym() -> String {
    format!("{PSEUDONYM_PREFIX}{}", str::uuid())
}

/// Removes `membership` from its firm. The caller checked the policy and the firm (404 otherwise).
pub async fn remove(membership: &FirmUser) -> laravel::Result<RemovalReport> {
    let (firm_id, user_id, membership_id) = (membership.firm_id, membership.user_id, membership.id);
    let pseudonym = new_pseudonym();
    let pseudonym_email = format!("{pseudonym}@{PSEUDONYM_EMAIL_DOMAIN}");
    let (report, attachment_objects) = Box::pin(with_erasure(async || {
        erase_member(firm_id, user_id, membership_id, &pseudonym, &pseudonym_email).await
    }))
    .await?;

    for (disk, path) in attachment_objects {
        if let Ok(store) = laravel::storage::disk(&disk) {
            let _ = store.delete(&path).await;
        }
    }

    Ok(report)
}

/// Everything the removal writes, inside the erasure transaction. Returns the report and the storage objects to
/// delete after the commit.
async fn erase_member(
    firm_id: i64,
    user_id: i64,
    membership_id: i64,
    pseudonym: &str,
    pseudonym_email: &str,
) -> laravel::Result<(RemovalReport, Vec<(String, String)>)> {
    deactivate_membership(firm_id, membership_id).await?;
    let (credentials_deleted, allow_list_entries_removed, oab_registrations_deactivated) =
        drop_member_access(firm_id, user_id).await?;
    let views_pseudonymized = pseudonymize_audit_logs(firm_id, user_id, pseudonym).await?;
    pseudonymize_vault_logs(firm_id, user_id, pseudonym).await?;
    release_member_duties(firm_id, user_id, pseudonym).await?;
    let activity_entries_pseudonymized = scrub_member_traces(firm_id, user_id, pseudonym).await?;

    let attachment_objects = Box::pin(erase_run_attachment_documents(firm_id, user_id)).await?;
    Box::pin(scrub_agent_runtime(firm_id, user_id)).await?;
    Box::pin(purge_personal_memories(firm_id, user_id)).await?;
    crate::services::document_validation::scrub_for_member(firm_id, user_id, "[removido]").await?;

    Box::pin(user_lifecycle::revoke_member_access(firm_id, user_id)).await?;

    let user_pseudonymized = pseudonymize_user_if_unused(user_id, pseudonym, pseudonym_email).await?;
    let report = RemovalReport {
        pseudonym: pseudonym.to_owned(),
        credentials_deleted,
        allow_list_entries_removed,
        oab_registrations_deactivated,
        views_pseudonymized,
        activity_entries_pseudonymized,
        user_pseudonymized,
    };
    Ok((report, attachment_objects))
}

async fn deactivate_membership(firm_id: i64, membership_id: i64) -> laravel::Result<()> {
    db::query!("SELECT id FROM firms WHERE id = {firm_id} FOR UPDATE")
        .scalar::<i64>()
        .await?;
    let mut membership = FirmUser::find_or_fail(membership_id).await?;
    user_lifecycle::ensure_not_last_active_admin(firm_id, &membership).await?;
    let next_revision = membership.revision + 1;
    update!(membership {
        active: false,
        status: MEMBER_STATUS_REMOVED.to_string(),
        removed_at: Some(laravel::now().timestamp()),
        revision: next_revision,
    })
    .await?;
    Ok(())
}

/// Court logins, Domicílio representatives, connector state, case allow-list entries and OAB registrations.
/// Returns the credentials deleted, the allow-list entries removed and the OAB registrations deactivated.
async fn drop_member_access(firm_id: i64, user_id: i64) -> laravel::Result<(u64, u64, u64)> {
    // Court logins held by the person: no retention, hard delete when the member leaves (#81 F5).
    let credentials_deleted =
        db::query!("DELETE FROM court_credentials WHERE firm_id = {firm_id} AND holder_user_id = {user_id}")
            .delete()
            .await?;
    // Domicílio representatives (#82): the person can no longer act for the client company; their CPF goes.
    db::query!("DELETE FROM domicilio_representatives WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .delete()
        .await?;
    Box::pin(delete_connector_state(firm_id, user_id)).await?;
    crate::services::public_api::revoke_all_for_member(firm_id, user_id).await?;
    crate::services::mcp::pseudonymize_member_in(firm_id, user_id).await?;
    let allow_list_entries_removed =
        db::query!("DELETE FROM case_members WHERE firm_id = {firm_id} AND user_id = {user_id}")
            .delete()
            .await?;
    let oab_registrations_deactivated = db::query!(
        "UPDATE member_oab_registrations SET active = false, updated_at = now() AT TIME ZONE 'UTC' \
             WHERE firm_id = {firm_id} AND user_id = {user_id} AND active = true"
    )
    .update()
    .await?;
    Ok((
        credentials_deleted,
        allow_list_entries_removed,
        oab_registrations_deactivated,
    ))
}

async fn pseudonymize_audit_logs(firm_id: i64, user_id: i64, pseudonym: &str) -> laravel::Result<u64> {
    let views_pseudonymized = db::query!(
        "UPDATE sealed_case_views SET user_id = NULL, user_pseudonym = {pseudonym} \
             WHERE firm_id = {firm_id} AND user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE confidential_access_logs SET user_id = NULL, user_pseudonym = {pseudonym} \
             WHERE firm_id = {firm_id} AND user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE security_incident_events SET actor_user_id = NULL, actor_pseudonym = {pseudonym} \
             WHERE firm_id = {firm_id} AND actor_user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(views_pseudonymized)
}

async fn pseudonymize_vault_logs(firm_id: i64, user_id: i64, pseudonym: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE vault_document_lifecycle_logs SET user_id = NULL, user_pseudonym = {pseudonym} \
             WHERE firm_id = {firm_id} AND user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE vault_disposal_requests SET requested_by_id = NULL, requested_by_pseudonym = {pseudonym} \
             WHERE firm_id = {firm_id} AND requested_by_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE vault_disposal_requests SET decided_by_id = NULL, decided_by_pseudonym = {pseudonym} \
             WHERE firm_id = {firm_id} AND decided_by_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE vault_disposal_terms SET requested_by_id = NULL, requested_by_pseudonym = {pseudonym} \
             WHERE firm_id = {firm_id} AND requested_by_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE vault_disposal_terms SET approved_by_id = NULL, approved_by_pseudonym = {pseudonym} \
             WHERE firm_id = {firm_id} AND approved_by_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn release_member_duties(firm_id: i64, user_id: i64, pseudonym: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE break_glass_requests SET status = 'revoked', updated_at = NOW() \
             WHERE firm_id = {firm_id} AND requester_user_id = {user_id} AND status IN ('pending', 'approved')"
    )
    .update()
    .await?;
    // Expiration and obligation alerts (#68): the member leaves responsibility (the sweep then notifies the admins
    // to reassign), and their actor references become pseudonyms in the history.
    db::query!(
        "UPDATE document_obligations SET responsible_user_id = NULL, created_by_user_id = NULL, \
             updated_by_user_id = NULL, closed_by_user_id = NULL, updated_at = now() AT TIME ZONE 'UTC' \
             WHERE firm_id = {firm_id} AND (responsible_user_id = {user_id} OR created_by_user_id = {user_id} \
             OR updated_by_user_id = {user_id} OR closed_by_user_id = {user_id})"
    )
    .update()
    .await?;
    pseudonymize_service_memberships(firm_id, user_id, pseudonym).await?;
    db::query!(
        "UPDATE legal_cases
         SET sealed_monitoring_opted_in_by = CASE WHEN sealed_monitoring_opted_in_by = {user_id} THEN NULL ELSE sealed_monitoring_opted_in_by END,
             sealed_monitoring_revoked_by = CASE WHEN sealed_monitoring_revoked_by = {user_id} THEN NULL ELSE sealed_monitoring_revoked_by END
         WHERE firm_id = {firm_id} AND (sealed_monitoring_opted_in_by = {user_id} OR sealed_monitoring_revoked_by = {user_id})"
    )
    .update()
    .await?;
    crate::services::taxes::pseudonymize_member_in(firm_id, user_id, pseudonym).await?;
    crate::services::month_closing::pseudonymize_member_in(firm_id, user_id, pseudonym).await?;
    crate::services::reports::schedules::remove_member_from_schedules(firm_id, user_id).await?;
    db::query!(
        "UPDATE document_obligation_events SET actor_user_id = NULL, actor_pseudonym = {pseudonym} \
             WHERE firm_id = {firm_id} AND actor_user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn pseudonymize_service_memberships(firm_id: i64, user_id: i64, pseudonym: &str) -> laravel::Result<()> {
    crate::services::signing::pseudonymize_member_in(firm_id, user_id, pseudonym).await?;
    crate::services::process_monitoring::pseudonymize_member_in(firm_id, user_id).await?;
    crate::services::court_filing::pseudonymize_member_in(firm_id, user_id, pseudonym).await?;
    crate::services::nfse::pseudonymize_member_in(firm_id, user_id, pseudonym).await?;
    crate::services::publications::watchlist::lifecycle::pseudonymize_member_in(firm_id, user_id).await?;
    crate::services::case_act_explanations::pseudonymize_member_in(firm_id, user_id).await?;
    Ok(())
}

async fn scrub_member_traces(firm_id: i64, user_id: i64, pseudonym: &str) -> laravel::Result<u64> {
    db::query!("DELETE FROM in_app_notifications WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .delete()
        .await?;
    db::query!("DELETE FROM notification_preferences WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .delete()
        .await?;
    db::query!("DELETE FROM mail_outbox WHERE firm_id = {firm_id} AND recipient_user_id = {user_id}")
        .delete()
        .await?;
    // The Domicílio opening log keeps who took ciência under the pseudonym (#81 I11): user id and CPF cleared.
    db::query!(
        "UPDATE domicilio_openings SET user_id = NULL, cpf = NULL, user_pseudonym = {pseudonym} \
             WHERE firm_id = {firm_id} AND user_id = {user_id}"
    )
    .update()
    .await?;
    let activity_entries_pseudonymized = db::query!(
        "UPDATE activity_log SET metadata = (metadata::jsonb - 'email')::json \
         WHERE user_id = {user_id} AND (firm_id = {firm_id} OR firm_id IS NULL) \
         AND jsonb_typeof(metadata::jsonb) = 'object' AND jsonb_exists(metadata::jsonb, 'email')"
    )
    .update()
    .await?;
    Ok(activity_entries_pseudonymized)
}

/// Pseudonymizes the `users` row once the person has no active membership left; returns whether it did.
async fn pseudonymize_user_if_unused(user_id: i64, pseudonym: &str, pseudonym_email: &str) -> laravel::Result<bool> {
    let still_active = FirmUser::query()
        .filter(
            FirmUser::user_id.eq(user_id) & FirmUser::removed_at.is_null() & FirmUser::status.ne(MEMBER_STATUS_REMOVED),
        )
        .exists()
        .await?;
    let user_pseudonymized = !still_active;
    if user_pseudonymized {
        let mut user = User::find_or_fail(user_id).await?;
        update!(user {
            name: pseudonym.to_owned(),
            email: pseudonym_email.to_owned(),
            email_verified_at: None,
            password: str::random(64),
            remember_token: None,
            deleted_at: Some(laravel::now().timestamp()),
        })
        .await?;
        db::query!("DELETE FROM sessions WHERE user_id = {user_id}")
            .delete()
            .await?;
        db::query!("DELETE FROM user_two_factor WHERE user_id = {user_id}")
            .delete()
            .await?;
    }
    Ok(user_pseudonymized)
}

async fn delete_connector_state(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    // External connectors (#58): delete delegated OAuth tokens and pending states when member leaves.
    db::query!("DELETE FROM connector_connections WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .delete()
        .await?;
    db::query!("DELETE FROM connector_oauth_states WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .delete()
        .await?;
    Ok(())
}

async fn scrub_agent_runtime(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    // Agent runtime (#52, ADR 0048): scrub encrypted payloads for the removed member's sessions/runs
    // (including `agent_tool_calls.result_encrypted` via `actaz.erasure`) while keeping metadata rows intact.
    let scrubbed_agent_payload = laravel::crypt::encrypt_string("[removido]")?;
    db::query!(
        "UPDATE agent_tool_calls tc SET result_encrypted = NULL \
         FROM agent_runs r \
         WHERE tc.run_id = r.id AND tc.firm_id = r.firm_id AND r.firm_id = {firm_id} AND r.user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_plan_revisions pr SET before_plan_encrypted = NULL, after_plan_encrypted = {scrubbed_agent_payload} \
         FROM agent_runs r \
         WHERE pr.run_id = r.id AND pr.firm_id = r.firm_id AND r.firm_id = {firm_id} AND r.user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_proposals p SET title_encrypted = {scrubbed_agent_payload}, payload_encrypted = {scrubbed_agent_payload}, \
         updated_at = now() AT TIME ZONE 'UTC' \
         FROM agent_runs r \
         WHERE p.run_id = r.id AND p.firm_id = r.firm_id AND r.firm_id = {firm_id} AND r.user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "DELETE FROM agent_run_attachments a \
         USING agent_runs r \
         WHERE a.run_id = r.id AND a.firm_id = r.firm_id AND r.firm_id = {firm_id} AND r.user_id = {user_id}"
    )
    .delete()
    .await?;
    scrub_agent_conversations(firm_id, user_id, &scrubbed_agent_payload).await
}

async fn scrub_agent_conversations(firm_id: i64, user_id: i64, scrubbed_agent_payload: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE agent_messages m SET content_encrypted = {scrubbed_agent_payload}, attachments_json = NULL \
         FROM agent_runs r \
         WHERE m.run_id = r.id AND m.firm_id = r.firm_id AND r.firm_id = {firm_id} AND r.user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_subtasks st SET objective_encrypted = {scrubbed_agent_payload}, output_encrypted = NULL, \
         updated_at = now() AT TIME ZONE 'UTC' \
         FROM agent_runs r \
         WHERE st.run_id = r.id AND st.firm_id = r.firm_id AND r.firm_id = {firm_id} AND r.user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_runs SET prompt_encrypted = {scrubbed_agent_payload}, plan_json_encrypted = NULL, \
         answer_encrypted = NULL, citations_json_encrypted = NULL, updated_at = now() AT TIME ZONE 'UTC' \
         WHERE firm_id = {firm_id} AND user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_sessions SET title_encrypted = {scrubbed_agent_payload}, updated_at = now() AT TIME ZONE 'UTC' \
         WHERE firm_id = {firm_id} AND user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn purge_personal_memories(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    let memory_ids: Vec<i64> = db::query!(
        "SELECT id FROM firm_memories WHERE firm_id = {firm_id} AND scope = 'personal' AND user_id = {user_id}"
    )
    .select_as::<i64>()
    .await?;
    for mem_id in memory_ids {
        crate::services::rag::purge_source(firm_id, crate::models::rag_chunk::SOURCE_FIRM_MEMORY, mem_id).await?;
        Box::pin(crate::services::agent_runtime::scrub_runs_for_source(
            firm_id,
            crate::models::rag_chunk::SOURCE_FIRM_MEMORY,
            mem_id,
            "[removido]",
        ))
        .await?;
    }
    db::query!("DELETE FROM firm_memories WHERE firm_id = {firm_id} AND scope = 'personal' AND user_id = {user_id}")
        .delete()
        .await?;
    Ok(())
}

async fn erase_run_attachment_documents(firm_id: i64, user_id: i64) -> laravel::Result<Vec<(String, String)>> {
    let doc_ids = attachment_document_ids(firm_id, user_id).await?;
    if doc_ids.is_empty() {
        return Ok(Vec::new());
    }
    for doc_id in &doc_ids {
        crate::services::rag::purge_source(firm_id, crate::models::rag_chunk::SOURCE_VAULT_DOCUMENT, *doc_id).await?;
    }
    let version_objects = erase_attachment_versions(firm_id, &doc_ids).await?;
    let mut objects = erase_attachment_documents(firm_id, user_id).await?;
    objects.extend(version_objects);
    Ok(objects)
}

async fn attachment_document_ids(firm_id: i64, user_id: i64) -> laravel::Result<Vec<i64>> {
    db::query!(
        "SELECT DISTINCT d.id
         FROM agent_run_attachments a
         JOIN agent_runs r ON r.firm_id = a.firm_id AND r.id = a.run_id
         JOIN vault_documents d ON d.firm_id = a.firm_id AND d.id = a.vault_document_id
         WHERE r.firm_id = {firm_id} AND r.user_id = {user_id}
           AND d.erased_at IS NULL
           AND d.retention_obligation = FALSE
           AND d.source_filing_proof_id IS NULL"
    )
    .select_as::<i64>()
    .await
}

async fn erase_attachment_versions(firm_id: i64, doc_ids: &[i64]) -> laravel::Result<Vec<(String, String)>> {
    let version_objects = db::query!(
        "SELECT v.disk, v.storage_path
         FROM vault_document_versions v
         WHERE v.firm_id = {firm_id} AND v.document_id IN ({...doc_ids}) AND v.erased_at IS NULL
         FOR UPDATE OF v"
    )
    .select_as::<(String, String)>()
    .await?;

    db::query!(
        "UPDATE vault_document_versions
         SET data_key_encrypted = '',
             change_note_encrypted = NULL,
             storage_path = 'erased/versions/' || firm_id::text || '/' || id::text,
             erased_at = now()
         WHERE firm_id = {firm_id} AND document_id IN ({...doc_ids}) AND erased_at IS NULL"
    )
    .update()
    .await?;
    Ok(version_objects)
}

async fn erase_attachment_documents(firm_id: i64, user_id: i64) -> laravel::Result<Vec<(String, String)>> {
    db::query!(
        "WITH eligible AS (
            SELECT DISTINCT d.firm_id, d.id, d.disk, d.storage_path
            FROM agent_run_attachments a
            JOIN agent_runs r ON r.firm_id = a.firm_id AND r.id = a.run_id
            JOIN vault_documents d ON d.firm_id = a.firm_id AND d.id = a.vault_document_id
            WHERE r.firm_id = {firm_id} AND r.user_id = {user_id}
              AND d.erased_at IS NULL
              AND d.retention_obligation = FALSE
              AND d.source_filing_proof_id IS NULL
         )
         UPDATE vault_documents d SET
            title_encrypted = '', kind = 'other', legal_case_id = NULL, contact_id = NULL,
            uploaded_by_id = NULL, retention_obligation = FALSE,
            lifecycle_state = 'descartado',
            digitized_by_name_encrypted = NULL, digitization_process_encrypted = NULL, legal_hold_reason_encrypted = NULL,
            storage_path = 'erased/' || d.firm_id::text || '/' || d.id::text,
            data_key_encrypted = '', mime_type = 'application/pdf', size_bytes = 1,
            sha256 = 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
            source_filing_proof_id = NULL, transcript_encrypted = NULL, transcript_model = NULL, transcribed_at = NULL,
            deleted_at = COALESCE(d.deleted_at, now()), updated_at = now(), erased_at = now()
         FROM eligible e
         WHERE d.firm_id = e.firm_id AND d.id = e.id
         RETURNING e.disk, e.storage_path"
    )
    .select_as::<(String, String)>()
    .await
}
