//! Human review decisions on staged watchlist hits (homonym verification, link, dismiss).

use laravel::db::{self, FromRow, Transaction};
use serde_json::json;

use crate::models::publication_watchlist::{STATUS_DISMISSED, STATUS_LINKED, TERMINAL_HIT_STATUSES};
use crate::models::{Contact, LegalCase, PublicationWatchlistHit, User, record_activity};

const HOMONYM_REQUIRED_MSG: &str = "Confirme a verificação de homônimos antes de vincular.";
const TERMINAL_REPLAY_MSG: &str = "Este resultado já foi analisado e não pode ser alterado.";
const REVISION_CONFLICT_MSG: &str = "Este resultado foi atualizado por outro usuário. Recarregue a página.";
const TARGET_REQUIRED_MSG: &str = "Selecione um contato ou um processo para vincular.";

#[derive(FromRow)]
struct LockedHit {
    contact_id: Option<i64>,
    status: String,
    revision: i64,
}

struct LinkUpdate {
    firm_id: i64,
    hit_id: i64,
    actor_id: i64,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
    expected_revision: i64,
}

/// Links a pending watchlist hit to a firm contact and/or visible case after explicit homonym confirmation.
pub async fn link_hit(
    firm_id: i64,
    hit_id: i64,
    actor: &User,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
    homonym_confirmed: bool,
    expected_revision: i64,
) -> laravel::Result<PublicationWatchlistHit> {
    if !homonym_confirmed {
        return Err(laravel::abort_with(422, HOMONYM_REQUIRED_MSG));
    }
    if contact_id.is_none() && legal_case_id.is_none() {
        return Err(laravel::abort_with(422, TARGET_REQUIRED_MSG));
    }

    let req = LinkUpdate {
        firm_id,
        hit_id,
        actor_id: actor.id,
        contact_id,
        legal_case_id,
        expected_revision,
    };
    let resolved_contact = db::transaction(async |tx| apply_link_tx(tx, &req).await).await?;

    record_activity(
        Some(firm_id),
        Some(actor.id),
        "publication_watchlist_hit.linked",
        Some("publication_watchlist_hit"),
        Some(hit_id),
        json!({ "contact_id": resolved_contact, "legal_case_id": legal_case_id }),
    )
    .await?;

    find_hit(firm_id, hit_id).await
}

/// Dismisses a pending watchlist hit (e.g., homonym or irrelevant communication).
pub async fn dismiss_hit(
    firm_id: i64,
    hit_id: i64,
    actor: &User,
    expected_revision: i64,
) -> laravel::Result<PublicationWatchlistHit> {
    db::transaction(async |tx| apply_dismiss_tx(tx, firm_id, hit_id, actor.id, expected_revision).await).await?;

    record_activity(
        Some(firm_id),
        Some(actor.id),
        "publication_watchlist_hit.dismissed",
        Some("publication_watchlist_hit"),
        Some(hit_id),
        json!({}),
    )
    .await?;

    find_hit(firm_id, hit_id).await
}

async fn apply_link_tx(tx: &mut Transaction<'_>, req: &LinkUpdate) -> laravel::Result<Option<i64>> {
    let locked = lock_hit(tx, req.firm_id, req.hit_id).await?;
    validate_transition(&locked, req.expected_revision)?;
    verify_targets(req.firm_id, req.actor_id, req.contact_id, req.legal_case_id).await?;

    let final_contact_id = req.contact_id.or(locked.contact_id);
    let now = laravel::now().timestamp();
    let updated = tx
        .query(
            "UPDATE publication_watchlist_hits
             SET status = $4, contact_id = $5, legal_case_id = $6,
                 homonym_confirmed = TRUE, reviewed_by_user_id = $7, reviewed_at = $8,
                 revision = revision + 1, updated_at = $8
             WHERE firm_id = $1 AND id = $2 AND revision = $3",
        )
        .bind(req.firm_id)
        .bind(req.hit_id)
        .bind(req.expected_revision)
        .bind(STATUS_LINKED)
        .bind(final_contact_id)
        .bind(req.legal_case_id)
        .bind(req.actor_id)
        .bind(now)
        .update()
        .await?;

    if updated != 1 {
        return Err(laravel::abort_with(409, REVISION_CONFLICT_MSG));
    }
    Ok(final_contact_id)
}

async fn apply_dismiss_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    hit_id: i64,
    actor_id: i64,
    expected_revision: i64,
) -> laravel::Result<()> {
    let locked = lock_hit(tx, firm_id, hit_id).await?;
    validate_transition(&locked, expected_revision)?;

    let now = laravel::now().timestamp();
    let updated = tx
        .query(
            "UPDATE publication_watchlist_hits
             SET status = $4, reviewed_by_user_id = $5, reviewed_at = $6,
                 revision = revision + 1, updated_at = $6
             WHERE firm_id = $1 AND id = $2 AND revision = $3",
        )
        .bind(firm_id)
        .bind(hit_id)
        .bind(expected_revision)
        .bind(STATUS_DISMISSED)
        .bind(actor_id)
        .bind(now)
        .update()
        .await?;

    if updated != 1 {
        return Err(laravel::abort_with(409, REVISION_CONFLICT_MSG));
    }
    Ok(())
}

async fn verify_targets(
    firm_id: i64,
    actor_id: i64,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
) -> laravel::Result<()> {
    if let Some(cid) = contact_id {
        let exists = Contact::query()
            .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(cid) & Contact::anonymized_at.is_null())
            .exists()
            .await?;
        if !exists {
            return Err(laravel::abort(404));
        }
    }
    if let Some(case_id) = legal_case_id {
        let _ = LegalCase::find_visible(actor_id, firm_id, case_id).await?;
    }
    Ok(())
}

async fn lock_hit(tx: &mut Transaction<'_>, firm_id: i64, hit_id: i64) -> laravel::Result<LockedHit> {
    tx.query(
        "SELECT contact_id, status, revision
         FROM publication_watchlist_hits
         WHERE firm_id = $1 AND id = $2
         FOR UPDATE",
    )
    .bind(firm_id)
    .bind(hit_id)
    .select_one_as::<LockedHit>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

fn validate_transition(locked: &LockedHit, expected_revision: i64) -> laravel::Result<()> {
    if TERMINAL_HIT_STATUSES.contains(&locked.status.as_str()) {
        return Err(laravel::abort_with(422, TERMINAL_REPLAY_MSG));
    }
    if locked.revision != expected_revision {
        return Err(laravel::abort_with(409, REVISION_CONFLICT_MSG));
    }
    Ok(())
}

async fn find_hit(firm_id: i64, hit_id: i64) -> laravel::Result<PublicationWatchlistHit> {
    PublicationWatchlistHit::query()
        .filter(PublicationWatchlistHit::firm_id.eq(firm_id) & PublicationWatchlistHit::id.eq(hit_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}
