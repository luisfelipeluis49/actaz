use laravel::auth::Authorizable;
use laravel::db;
use serde_json::{Map, json};

use crate::models::{Contact, ContactPolicy, User, record_activity};
use crate::services::{crm_funnel, crm_retention, follow_ups};

pub async fn merge(user: &User, firm_id: i64, source_id: i64, target_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        crm_funnel::lock_funnel(tx, firm_id).await?;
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
        let source = contacts
            .iter()
            .find(|contact| contact.id == source_id)
            .ok_or_else(|| laravel::abort(404))?;
        let target = contacts
            .iter()
            .find(|contact| contact.id == target_id)
            .ok_or_else(|| laravel::abort(404))?;
        user.authorize(ContactPolicy::erase, source).await?;
        if source_id == target_id || source.anonymized_at.is_some() || target.anonymized_at.is_some() {
            return Err(crm_funnel::field_error(
                "target_contact_id",
                "Selecione outro contato que não esteja anonimizado.",
            ));
        }
        let blockers = tx.query("SELECT
            EXISTS(SELECT 1 FROM invoices WHERE firm_id=$1 AND client_contact_id=$2),
            EXISTS(SELECT 1 FROM case_fee_agreements a LEFT JOIN legal_cases lc ON lc.firm_id=a.firm_id AND lc.id=a.legal_case_id
                WHERE a.firm_id=$1 AND (a.client_contact_id=$2 OR lc.contact_id=$2)),
            EXISTS(SELECT 1 FROM case_fee_events e LEFT JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                WHERE e.firm_id=$1 AND (e.client_contact_id=$2 OR e.opposing_contact_id=$2 OR lc.contact_id=$2)),
            EXISTS(SELECT 1 FROM case_fee_reciprocal_obligations r
                JOIN case_fee_events e ON e.firm_id=r.firm_id AND e.id=r.event_id
                WHERE r.firm_id=$1 AND (r.client_contact_id=$2 OR e.client_contact_id=$2 OR e.opposing_contact_id=$2))")
            .bind(firm_id).bind(source_id)
            .select_one_as::<(bool,bool,bool,bool)>().await?.ok_or_else(||laravel::abort(500))?;
        let mut blocked_kinds = Vec::new();
        if blockers.0 { blocked_kinds.push("faturas"); }
        if blockers.1 { blocked_kinds.push("acordos de honorários"); }
        if blockers.2 { blocked_kinds.push("eventos de honorários"); }
        if blockers.3 { blocked_kinds.push("obrigações recíprocas"); }
        if !blocked_kinds.is_empty() {
            return Err(crm_funnel::field_error(
                "target_contact_id",
                &format!("Não é possível mesclar o contato enquanto houver: {}.", blocked_kinds.join(", ")),
            ));
        }
        if crm_retention::is_client(firm_id, source_id).await? && !crm_retention::is_client(firm_id, target_id).await? {
            return Err(crm_funnel::field_error(
                "target_contact_id",
                "Mescle o lead no cliente, não o contrário.",
            ));
        }

        tx.query("SELECT id FROM opportunities WHERE firm_id = $1 AND contact_id IN ($2, $3) ORDER BY id FOR UPDATE")
            .bind(firm_id)
            .bind(source_id)
            .bind(target_id)
            .select_as::<(i64,)>()
            .await?;
        // ADR 0023: case edits can lock a case before its contact. Defer the merge if any case is busy.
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
            return Err(crm_funnel::field_error(
                "target_contact_id",
                "Há um processo em edição. Tente mesclar os contatos novamente.",
            ));
        }
        tx.query("SET CONSTRAINTS ALL DEFERRED").statement().await?;
        tx.query("SET LOCAL actaz.crm_merge = 'on'").statement().await?;

        let mut moved = Map::new();
        // These records keep their opportunity foreign key when the opportunity moves.
        macro_rules! count_linked {
            ($table:literal) => {
                tx.query(concat!(
                    "SELECT count(*) FROM ",
                    $table,
                    " child JOIN opportunities o
                    ON o.firm_id = child.firm_id AND o.id = child.opportunity_id
                    WHERE o.firm_id = $1 AND o.contact_id = $2",
                ))
                .bind(firm_id)
                .bind(source_id)
                .scalar::<i64>()
                .await?
                .unwrap_or_default()
            };
        }
        moved.insert("proposals".into(), json!(count_linked!("proposals")));
        moved.insert(
            "opposing_parties".into(),
            json!(count_linked!("opportunity_opposing_parties")),
        );
        moved.insert(
            "conflict_clearances".into(),
            json!(count_linked!("conflict_clearances")),
        );

        macro_rules! move_rows {
            ($table:literal, $key:literal) => {
                let count = tx
                    .query(concat!(
                        "UPDATE ",
                        $table,
                        " SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2"
                    ))
                    .bind(firm_id)
                    .bind(source_id)
                    .bind(target_id)
                    .update()
                    .await?;
                moved.insert($key.into(), json!(count));
            };
        }
        move_rows!("opportunities", "opportunities");
        move_rows!("contact_consents", "consents");
        move_rows!("contact_interactions", "interactions");
        move_rows!("follow_ups", "follow_ups");
        move_rows!("intake_checklists", "checklists");
        move_rows!("legal_cases", "legal_cases");
        tx.query("UPDATE vault_documents SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2")
            .bind(firm_id)
            .bind(source_id)
            .bind(target_id)
            .update()
            .await?;
        crate::services::signing::merge_contact_in(tx, firm_id, source_id, target_id).await?;
        tx.query("UPDATE document_obligations SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2")
            .bind(firm_id)
            .bind(source_id)
            .bind(target_id)
            .update()
            .await?;
        tx.query("UPDATE document_generations SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2")
            .bind(firm_id)
            .bind(source_id)
            .bind(target_id)
            .update()
            .await?;
        move_rows!("domicilio_clients", "domicilio_clients");
        move_rows!("whatsapp_threads", "whatsapp_threads");
        move_rows!("whatsapp_messages", "whatsapp_messages");
        move_rows!("data_subject_requests", "data_subject_requests");
        let portal_accesses_moved = tx
            .query(
                "UPDATE portal_accesses
                 SET contact_id = $3
                 WHERE firm_id = $1 AND contact_id = $2
                   AND NOT EXISTS (
                       SELECT 1 FROM portal_accesses t WHERE t.firm_id = $1 AND t.contact_id = $3
                   )",
            )
            .bind(firm_id)
            .bind(source_id)
            .bind(target_id)
            .update()
            .await?;
        tx.query("DELETE FROM portal_accesses WHERE firm_id = $1 AND contact_id = $2")
            .bind(firm_id)
            .bind(source_id)
            .delete()
            .await?;
        moved.insert("portal_accesses".into(), json!(portal_accesses_moved));
        let capture_entries = tx
            .query(
                "UPDATE channel_capture_entries
                 SET contact_id = $3, potential_duplicate = FALSE, duplicate_candidate_ids = '[]'::jsonb, updated_at = now()
                 WHERE firm_id = $1 AND contact_id = $2",
            )
            .bind(firm_id)
            .bind(source_id)
            .bind(target_id)
            .update()
            .await?;
        tx.query(
            "UPDATE channel_capture_entries
             SET potential_duplicate = FALSE, duplicate_candidate_ids = '[]'::jsonb, updated_at = now()
             WHERE firm_id = $1 AND contact_id = $3 AND potential_duplicate = TRUE
               AND duplicate_candidate_ids @> to_jsonb($2::bigint)",
        )
        .bind(firm_id)
        .bind(source_id)
        .bind(target_id)
        .update()
        .await?;
        moved.insert("channel_capture_entries".into(), json!(capture_entries));
        let finance_documents = tx.query("SELECT count(*) FROM finance_contact_documents WHERE firm_id=$1 AND contact_id=$2")
            .bind(firm_id).bind(source_id).scalar::<i64>().await?.unwrap_or(0);
        tx.query("INSERT INTO finance_contact_documents(firm_id,contact_id,document_kind,document_encrypted,updated_by,updated_at)
            SELECT firm_id,$3,document_kind,document_encrypted,updated_by,now() FROM finance_contact_documents
            WHERE firm_id=$1 AND contact_id=$2 ON CONFLICT(firm_id,contact_id) DO NOTHING")
            .bind(firm_id).bind(source_id).bind(target_id).insert().await?;
        tx.query("DELETE FROM finance_contact_documents WHERE firm_id=$1 AND contact_id=$2")
            .bind(firm_id).bind(source_id).delete().await?;
        moved.insert("finance_contact_documents".into(), json!(finance_documents));
        let finance_charges = tx.query("UPDATE finance_charges SET contact_id=$3 WHERE firm_id=$1 AND contact_id=$2")
            .bind(firm_id).bind(source_id).bind(target_id).update().await?;
        moved.insert("finance_charges".into(), json!(finance_charges));
        let finance_links = tx
            .query("UPDATE finance_entry_links SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2")
            .bind(firm_id)
            .bind(source_id)
            .bind(target_id)
            .update()
            .await?;
        moved.insert("finance_entry_links".into(), json!(finance_links));
        let fund_receipts = tx
            .query("UPDATE client_fund_receipts SET contact_id=$3 WHERE firm_id=$1 AND contact_id=$2")
            .bind(firm_id)
            .bind(source_id)
            .bind(target_id)
            .update()
            .await?;
        moved.insert("client_fund_receipts".into(), json!(fund_receipts));
        let fund_authorizations = tx
            .query("UPDATE fee_retention_authorizations SET contact_id=$3 WHERE firm_id=$1 AND contact_id=$2")
            .bind(firm_id)
            .bind(source_id)
            .bind(target_id)
            .update()
            .await?;
        moved.insert("fee_retention_authorizations".into(), json!(fund_authorizations));
        let fund_statements = tx
            .query("UPDATE client_fund_statements SET contact_id=$3 WHERE firm_id=$1 AND contact_id=$2")
            .bind(firm_id)
            .bind(source_id)
            .bind(target_id)
            .update()
            .await?;
        moved.insert("client_fund_statements".into(), json!(fund_statements));
        let fund_bank_detail_moved = tx
            .query("SELECT EXISTS(SELECT 1 FROM client_fund_bank_details WHERE firm_id=$1 AND contact_id=$2)")
            .bind(firm_id)
            .bind(source_id)
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        tx.query(
            "INSERT INTO client_fund_bank_details(firm_id,contact_id,details_encrypted,updated_at)
            SELECT firm_id,$3,details_encrypted,now() FROM client_fund_bank_details WHERE firm_id=$1 AND contact_id=$2
            ON CONFLICT(firm_id,contact_id) DO NOTHING",
        )
        .bind(firm_id)
        .bind(source_id)
        .bind(target_id)
        .insert()
        .await?;
        tx.query("DELETE FROM client_fund_bank_details WHERE firm_id=$1 AND contact_id=$2")
            .bind(firm_id)
            .bind(source_id)
            .delete()
            .await?;
        moved.insert(
            "client_fund_bank_details".into(),
            json!(i64::from(fund_bank_detail_moved)),
        );
        let title_links = tx
            .query("UPDATE finance_title_links SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2")
            .bind(firm_id)
            .bind(source_id)
            .bind(target_id)
            .update()
            .await?;
        moved.insert("finance_title_links".into(), json!(title_links));
        let collection_outbox = tx
            .query("UPDATE collection_outbox SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2")
            .bind(firm_id)
            .bind(source_id)
            .bind(target_id)
            .update()
            .await?;
        moved.insert("collection_outbox".into(), json!(collection_outbox));
        tx.query("SET LOCAL actaz.crm_merge = 'off'").statement().await?;
        tx.query("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;

        tx.query(
            "UPDATE contacts t SET email = COALESCE(t.email, s.email), phone = COALESCE(t.phone, s.phone),
             subject = COALESCE(t.subject, s.subject), description = COALESCE(t.description, s.description),
             legal_basis = COALESCE(t.legal_basis, s.legal_basis),
             privacy_acknowledged_at = COALESCE(t.privacy_acknowledged_at, s.privacy_acknowledged_at),
             updated_at = now()
             FROM contacts s WHERE s.firm_id = $1 AND s.id = $2 AND t.firm_id = s.firm_id AND t.id = $3",
        )
        .bind(firm_id)
        .bind(source_id)
        .bind(target_id)
        .update()
        .await?;
        tx.query("DELETE FROM contacts WHERE firm_id = $1 AND id = $2")
            .bind(firm_id)
            .bind(source_id)
            .statement()
            .await?;

        let other_open = tx
            .query(
                "SELECT id FROM opportunities WHERE firm_id = $1 AND contact_id = $2 AND status = 'open'
             ORDER BY created_at, id OFFSET 1",
            )
            .bind(firm_id)
            .bind(target_id)
            .select_as::<(i64,)>()
            .await?;
        for (id,) in other_open {
            follow_ups::cancel_open(firm_id, follow_ups::Scope::Opportunity(id), "merged", Some(user.id)).await?;
        }

        record_activity(
            Some(firm_id),
            Some(user.id),
            "crm.contact.merged",
            Some("contact"),
            Some(target_id),
            json!({ "source_contact_id": source_id, "target_contact_id": target_id, "moved": moved }),
        )
        .await?;
        Ok(())
    })
    .await
}
