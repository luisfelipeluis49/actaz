use laravel::auth::Authorizable;
use laravel::db::{self, Transaction};
use serde_json::{Map, Value, json};

use crate::models::{Contact, ContactPolicy, User, record_activity};
use crate::services::{crm_conflicts, crm_funnel, crm_retention, follow_ups, portal};

mod fund_bank_details;
mod payer_document;
mod references;

pub use references::{CONTACT_REFERENCES, Treatment};

/// The firm and the two contacts a merge works on; every query binds them as `$1`, `$2`, `$3`.
#[derive(Clone, Copy)]
struct Ids {
    firm_id: i64,
    source_id: i64,
    target_id: i64,
}

type Moved = Map<String, Value>;

pub async fn merge(user: &User, firm_id: i64, source_id: i64, target_id: i64) -> laravel::Result<()> {
    let ids = Ids {
        firm_id,
        source_id,
        target_id,
    };
    db::transaction(async |tx| {
        crm_funnel::lock_funnel(tx, firm_id).await?;
        ensure_mergeable(tx, user, ids).await?;
        lock_related_rows(tx, ids).await?;
        tx.query("SET CONSTRAINTS ALL DEFERRED").statement().await?;
        tx.query("SET LOCAL actaz.crm_merge = 'on'").statement().await?;

        crm_conflicts::forget_client_checks(firm_id, source_id, user).await?;
        // Before the requests move: a waiting e-mail goes to the address of the contact that ends. Its requests count as
        // unannounced again, so the remaining contact hears of them.
        portal::cancel_waiting_mails(firm_id, source_id).await?;
        let mut moved = Map::new();
        move_crm_records(tx, ids, &mut moved).await?;
        move_watchlist_records(tx, ids, &mut moved).await?;
        link_assistant_reads(tx, ids).await?;
        move_portal_records(tx, ids, &mut moved).await?;
        move_capture_entries(tx, ids, &mut moved).await?;
        move_finance_records(tx, ids, &mut moved).await?;
        move_funds_and_billing(tx, ids, &mut moved).await?;
        tx.query("SET LOCAL actaz.crm_merge = 'off'").statement().await?;
        tx.query("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;

        absorb_source(tx, ids).await?;
        cancel_extra_follow_ups(tx, user, ids).await?;
        record_merge(user, ids, moved).await
    })
    .await
}

fn target_error(message: &str) -> laravel::Error {
    crm_funnel::field_error("target_contact_id", message)
}

/// Loads both contacts, authorizes the erasure of the source and rejects every merge the rules forbid.
async fn ensure_mergeable(tx: &mut Transaction<'_>, user: &User, ids: Ids) -> laravel::Result<()> {
    let Ids {
        firm_id,
        source_id,
        target_id,
    } = ids;
    tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id IN ($2, $3) ORDER BY id FOR UPDATE")
        .bind(firm_id)
        .bind(source_id)
        .bind(target_id)
        .select_as::<(i64,)>()
        .await?;
    let contacts = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.is_in([source_id, target_id]))
        .get()
        .await?;
    let find = |id: i64| {
        contacts
            .iter()
            .find(|contact| contact.id == id)
            .ok_or_else(|| laravel::abort(404))
    };
    let (source, target) = (find(source_id)?, find(target_id)?);
    user.authorize(ContactPolicy::erase, source).await?;
    if source_id == target_id || source.anonymized_at.is_some() || target.anonymized_at.is_some() {
        return Err(target_error("Selecione outro contato que não esteja anonimizado."));
    }
    ensure_no_financial_blockers(tx, ids).await?;
    if crm_retention::is_client(firm_id, source_id).await? && !crm_retention::is_client(firm_id, target_id).await? {
        return Err(target_error("Mescle o lead no cliente, não o contrário."));
    }
    ensure_no_text_is_lost(source, target)
}

/// One text of each kind survives the merge. When the other one cannot be read, nobody can tell what would be lost, and
/// a key found later may still open it (#519). A text that moves into an empty field keeps its bytes.
fn ensure_no_text_is_lost(source: &Contact, target: &Contact) -> laravel::Result<()> {
    let pairs = [
        ("assunto", &source.subject, &target.subject),
        ("descrição", &source.description, &target.description),
    ];
    for (field, moved, kept) in pairs {
        if moved.is_none() || kept.is_none() {
            continue;
        }
        let damaged = [(source, moved), (target, kept)];
        if let Some((contact, _)) = damaged.into_iter().find(|(_, text)| text.is_unreadable()) {
            return Err(target_error(&format!(
                "O campo {field} do contato {} está ilegível, e a mesclagem apagaria um dos dois textos. Digite-o de novo \
                 em “Editar triagem” desse contato ou peça ao suporte para apagá-lo, e mescle outra vez.",
                contact.name
            )));
        }
    }
    Ok(())
}

async fn ensure_no_financial_blockers(tx: &mut Transaction<'_>, ids: Ids) -> laravel::Result<()> {
    let blockers = tx.query("SELECT
            EXISTS(SELECT 1 FROM invoices WHERE firm_id=$1 AND client_contact_id=$2),
            EXISTS(SELECT 1 FROM case_fee_agreements a LEFT JOIN legal_cases lc ON lc.firm_id=a.firm_id AND lc.id=a.legal_case_id
                WHERE a.firm_id=$1 AND (a.client_contact_id=$2 OR lc.contact_id=$2)),
            EXISTS(SELECT 1 FROM case_fee_events e LEFT JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                WHERE e.firm_id=$1 AND (e.client_contact_id=$2 OR e.opposing_contact_id=$2 OR lc.contact_id=$2)),
            EXISTS(SELECT 1 FROM case_fee_reciprocal_obligations r
                JOIN case_fee_events e ON e.firm_id=r.firm_id AND e.id=r.event_id
                WHERE r.firm_id=$1 AND (r.client_contact_id=$2 OR e.client_contact_id=$2 OR e.opposing_contact_id=$2))")
        .bind(ids.firm_id).bind(ids.source_id)
        .select_one_as::<(bool,bool,bool,bool)>().await?.ok_or_else(||laravel::abort(500))?;
    let kinds = [
        "faturas",
        "acordos de honorários",
        "eventos de honorários",
        "obrigações recíprocas",
    ];
    let flags = [blockers.0, blockers.1, blockers.2, blockers.3];
    let blocked: Vec<&str> = kinds
        .into_iter()
        .zip(flags)
        .filter(|(_, flag)| *flag)
        .map(|(kind, _)| kind)
        .collect();
    if blocked.is_empty() {
        return Ok(());
    }
    Err(target_error(&format!(
        "Não é possível mesclar o contato enquanto houver: {}.",
        blocked.join(", ")
    )))
}

/// Locks the opportunities and defers the merge when a case is being edited (ADR 0023: case edits can lock a case
/// before its contact).
async fn lock_related_rows(tx: &mut Transaction<'_>, ids: Ids) -> laravel::Result<()> {
    let Ids {
        firm_id,
        source_id,
        target_id,
    } = ids;
    tx.query("SELECT id FROM opportunities WHERE firm_id = $1 AND contact_id IN ($2, $3) ORDER BY id FOR UPDATE")
        .bind(firm_id)
        .bind(source_id)
        .bind(target_id)
        .select_as::<(i64,)>()
        .await?;
    let cases_locked = tx
        .query(
            "SELECT count(*) = (
                 SELECT count(*) FROM legal_cases WHERE firm_id = $1 AND contact_id IN ($2, $3)
             ) FROM (
                 SELECT id FROM legal_cases WHERE firm_id = $1 AND contact_id IN ($2, $3)
                 ORDER BY id FOR SHARE SKIP LOCKED
             ) locked",
        )
        .bind(firm_id)
        .bind(source_id)
        .bind(target_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !cases_locked {
        return Err(target_error(
            "Há um processo em edição. Tente mesclar os contatos novamente.",
        ));
    }
    Ok(())
}

/// Counts the records that keep their opportunity foreign key when the opportunity moves.
macro_rules! count_linked {
    ($tx:expr, $ids:expr, $table:literal) => {
        $tx.query(concat!(
            "SELECT count(*) FROM ",
            $table,
            " child JOIN opportunities o
                    ON o.firm_id = child.firm_id AND o.id = child.opportunity_id
                    WHERE o.firm_id = $1 AND o.contact_id = $2",
        ))
        .bind($ids.firm_id)
        .bind($ids.source_id)
        .scalar::<i64>()
        .await?
        .unwrap_or_default()
    };
}

/// Moves every row of `$table` from the source to the target contact and records the count under `$key`.
macro_rules! move_rows {
    ($tx:expr, $ids:expr, $moved:expr, $table:literal, $key:literal) => {
        let count = $tx
            .query(concat!(
                "UPDATE ",
                $table,
                " SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2"
            ))
            .bind($ids.firm_id)
            .bind($ids.source_id)
            .bind($ids.target_id)
            .update()
            .await?;
        $moved.insert($key.into(), json!(count));
    };
}

/// Runs a statement that takes the firm, the source and the target contact as `$1`, `$2` and `$3`.
async fn run_update(tx: &mut Transaction<'_>, ids: Ids, sql: &'static str) -> laravel::Result<u64> {
    tx.query(sql)
        .bind(ids.firm_id)
        .bind(ids.source_id)
        .bind(ids.target_id)
        .update()
        .await
}

async fn count_opportunity_links(tx: &mut Transaction<'_>, ids: Ids, moved: &mut Moved) -> laravel::Result<()> {
    moved.insert("proposals".into(), json!(count_linked!(tx, ids, "proposals")));
    moved.insert(
        "opposing_parties".into(),
        json!(count_linked!(tx, ids, "opportunity_opposing_parties")),
    );
    moved.insert(
        "conflict_clearances".into(),
        json!(count_linked!(tx, ids, "conflict_clearances")),
    );
    Ok(())
}

async fn move_crm_records(tx: &mut Transaction<'_>, ids: Ids, moved: &mut Moved) -> laravel::Result<()> {
    count_opportunity_links(tx, ids, moved).await?;
    move_rows!(tx, ids, moved, "opportunities", "opportunities");
    move_rows!(tx, ids, moved, "contact_consents", "consents");
    move_rows!(tx, ids, moved, "contact_interactions", "interactions");
    move_rows!(tx, ids, moved, "follow_ups", "follow_ups");
    move_rows!(tx, ids, moved, "intake_checklists", "checklists");
    move_rows!(tx, ids, moved, "legal_cases", "legal_cases");
    move_rows!(tx, ids, moved, "document_requirements", "document_requirements");
    run_update(
        tx,
        ids,
        "UPDATE vault_documents SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2",
    )
    .await?;
    crate::services::signing::merge_contact_in(tx, ids.firm_id, ids.source_id, ids.target_id).await?;
    run_update(
        tx,
        ids,
        "UPDATE document_obligations SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2",
    )
    .await?;
    run_update(
        tx,
        ids,
        "UPDATE document_generations SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2",
    )
    .await?;
    crate::services::case_act_explanations::merge_contact_in(tx, ids.firm_id, ids.source_id, ids.target_id).await?;
    move_rows!(tx, ids, moved, "domicilio_clients", "domicilio_clients");
    move_rows!(tx, ids, moved, "whatsapp_threads", "whatsapp_threads");
    move_rows!(tx, ids, moved, "whatsapp_messages", "whatsapp_messages");
    move_rows!(tx, ids, moved, "data_subject_requests", "data_subject_requests");
    move_assistant_records(tx, ids).await
}

/// Assistant runs and sessions about the source (#393, ADR 0083), in the lock order of `crm_retention::hold_contact`.
async fn move_assistant_records(tx: &mut Transaction<'_>, ids: Ids) -> laravel::Result<()> {
    for sql in [
        "UPDATE agent_runs SET contact_id = $3 WHERE firm_id = $1 AND id IN (
             SELECT id FROM agent_runs WHERE firm_id = $1 AND contact_id = $2 ORDER BY id FOR NO KEY UPDATE)",
        "UPDATE agent_sessions SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2",
    ] {
        run_update(tx, ids, sql).await?;
    }
    Ok(())
}

async fn move_watchlist_records(tx: &mut Transaction<'_>, ids: Ids, moved: &mut Moved) -> laravel::Result<()> {
    let count = crate::services::publications::watchlist::lifecycle::merge_contact_in(
        tx,
        ids.firm_id,
        ids.source_id,
        ids.target_id,
    )
    .await?;
    moved.insert("publication_watchlists".into(), json!(count));
    Ok(())
}

/// The assistant's calls that read the source also count as reads of the target (#393), so erasing the target later
/// reaches them. The table is append-only: the old link stays and points to nobody.
async fn link_assistant_reads(tx: &mut Transaction<'_>, ids: Ids) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO agent_tool_call_sources
             (firm_id, tool_call_id, run_id, source_type, source_id, legal_case_id, created_at)
         SELECT firm_id, tool_call_id, run_id, source_type, $3, legal_case_id, created_at
         FROM agent_tool_call_sources
         WHERE firm_id = $1 AND source_type = 'contact' AND source_id = $2
         ON CONFLICT DO NOTHING",
    )
    .bind(ids.firm_id)
    .bind(ids.source_id)
    .bind(ids.target_id)
    .insert()
    .await?;
    Ok(())
}

/// The access and the log of the portal follow the contact. Its open sessions and sign-in codes end: the client signs
/// in again as the remaining contact.
async fn move_portal_records(tx: &mut Transaction<'_>, ids: Ids, moved: &mut Moved) -> laravel::Result<()> {
    let portal_accesses_moved = run_update(
        tx,
        ids,
        "UPDATE portal_accesses
                 SET contact_id = $3
                 WHERE firm_id = $1 AND contact_id = $2
                   AND NOT EXISTS (
                       SELECT 1 FROM portal_accesses t WHERE t.firm_id = $1 AND t.contact_id = $3
                   )",
    )
    .await?;
    tx.query("DELETE FROM portal_accesses WHERE firm_id = $1 AND contact_id = $2")
        .bind(ids.firm_id)
        .bind(ids.source_id)
        .delete()
        .await?;
    moved.insert("portal_accesses".into(), json!(portal_accesses_moved));
    for sql in [
        "DELETE FROM portal_sessions WHERE firm_id = $1 AND contact_id = $2",
        "DELETE FROM portal_login_tokens WHERE firm_id = $1 AND contact_id = $2",
    ] {
        tx.query(sql).bind(ids.firm_id).bind(ids.source_id).delete().await?;
    }
    for sql in [
        "UPDATE portal_audit_logs SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2",
        "UPDATE mail_outbox SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2",
    ] {
        run_update(tx, ids, sql).await?;
    }
    Ok(())
}

async fn move_capture_entries(tx: &mut Transaction<'_>, ids: Ids, moved: &mut Moved) -> laravel::Result<()> {
    let capture_entries = run_update(
        tx,
        ids,
        "UPDATE channel_capture_entries
                 SET contact_id = $3, potential_duplicate = FALSE, duplicate_candidate_ids = '[]'::jsonb, updated_at = now()
                 WHERE firm_id = $1 AND contact_id = $2",
    )
    .await?;
    run_update(
        tx,
        ids,
        "UPDATE channel_capture_entries
             SET potential_duplicate = FALSE, duplicate_candidate_ids = '[]'::jsonb, updated_at = now()
             WHERE firm_id = $1 AND contact_id = $3 AND potential_duplicate = TRUE
               AND duplicate_candidate_ids @> to_jsonb($2::bigint)",
    )
    .await?;
    moved.insert("channel_capture_entries".into(), json!(capture_entries));
    Ok(())
}

async fn move_finance_records(tx: &mut Transaction<'_>, ids: Ids, moved: &mut Moved) -> laravel::Result<()> {
    let finance_documents = payer_document::move_payer_document(tx, ids).await?;
    moved.insert("finance_contact_documents".into(), json!(finance_documents));
    let updates = [
        (
            "finance_charges",
            "UPDATE finance_charges SET contact_id=$3 WHERE firm_id=$1 AND contact_id=$2",
        ),
        (
            "finance_entry_links",
            "UPDATE finance_entry_links SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2",
        ),
    ];
    for (key, sql) in updates {
        moved.insert(key.into(), json!(run_update(tx, ids, sql).await?));
    }
    Ok(())
}

async fn move_funds_and_billing(tx: &mut Transaction<'_>, ids: Ids, moved: &mut Moved) -> laravel::Result<()> {
    let updates = [
        (
            "client_fund_receipts",
            "UPDATE client_fund_receipts SET contact_id=$3 WHERE firm_id=$1 AND contact_id=$2",
        ),
        (
            "fee_retention_authorizations",
            "UPDATE fee_retention_authorizations SET contact_id=$3 WHERE firm_id=$1 AND contact_id=$2",
        ),
        (
            "client_fund_statements",
            "UPDATE client_fund_statements SET contact_id=$3 WHERE firm_id=$1 AND contact_id=$2",
        ),
    ];
    for (key, sql) in updates {
        moved.insert(key.into(), json!(run_update(tx, ids, sql).await?));
    }
    fund_bank_details::move_fund_bank_details(tx, ids, moved).await?;
    crate::services::finance_collection::cancel_contact_outbox_on_merge_tx(tx, ids.firm_id, ids.source_id).await?;
    let tail = [
        (
            "finance_title_links",
            "UPDATE finance_title_links SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2",
        ),
        (
            "collection_outbox",
            "UPDATE collection_outbox SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2",
        ),
    ];
    for (key, sql) in tail {
        moved.insert(key.into(), json!(run_update(tx, ids, sql).await?));
    }
    Ok(())
}

/// Fills the target's empty fields from the source, then deletes the source.
async fn absorb_source(tx: &mut Transaction<'_>, ids: Ids) -> laravel::Result<()> {
    payer_document::drop_unreadable_old_number(tx, ids).await?;
    run_update(
        tx,
        ids,
        "UPDATE contacts t SET email = COALESCE(t.email, s.email), phone = COALESCE(t.phone, s.phone),
             contact_person = COALESCE(t.contact_person, s.contact_person),
             tax_document_encrypted = COALESCE(t.tax_document_encrypted, s.tax_document_encrypted),
             subject = COALESCE(t.subject, s.subject), description = COALESCE(t.description, s.description),
             is_simples_nacional = CASE WHEN t.is_company THEN COALESCE(t.is_simples_nacional, s.is_simples_nacional) ELSE NULL END,
             legal_basis = COALESCE(t.legal_basis, s.legal_basis),
             privacy_acknowledged_at = COALESCE(t.privacy_acknowledged_at, s.privacy_acknowledged_at),
             updated_at = now()
             FROM contacts s WHERE s.firm_id = $1 AND s.id = $2 AND t.firm_id = s.firm_id AND t.id = $3",
    )
    .await?;
    tx.query("DELETE FROM contacts WHERE firm_id = $1 AND id = $2")
        .bind(ids.firm_id)
        .bind(ids.source_id)
        .statement()
        .await?;
    crate::services::contact_match_keys::recompute_for_contact(tx, ids.firm_id, ids.target_id).await?;
    Ok(())
}

/// The target keeps only its oldest open opportunity's follow-ups.
async fn cancel_extra_follow_ups(tx: &mut Transaction<'_>, user: &User, ids: Ids) -> laravel::Result<()> {
    let other_open = tx
        .query(
            "SELECT id FROM opportunities WHERE firm_id = $1 AND contact_id = $2 AND status = 'open'
             ORDER BY created_at, id OFFSET 1",
        )
        .bind(ids.firm_id)
        .bind(ids.target_id)
        .select_as::<(i64,)>()
        .await?;
    for (id,) in other_open {
        follow_ups::cancel_open(ids.firm_id, follow_ups::Scope::Opportunity(id), "merged", Some(user.id)).await?;
    }
    Ok(())
}

async fn record_merge(user: &User, ids: Ids, moved: Moved) -> laravel::Result<()> {
    record_activity(
        Some(ids.firm_id),
        Some(user.id),
        "crm.contact.merged",
        Some("contact"),
        Some(ids.target_id),
        json!({ "source_contact_id": ids.source_id, "target_contact_id": ids.target_id, "moved": moved }),
    )
    .await?;
    Ok(())
}
