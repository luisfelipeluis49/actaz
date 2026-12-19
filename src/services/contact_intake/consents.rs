use laravel::auth::Authorizable;
use laravel::db;
use laravel::model::create;
use serde_json::json;

use crate::models::contact_consent::{ConsentPurpose, ContactConsent, ContactConsentPolicy};
use crate::models::{Contact, User, record_activity};
use crate::services::crm_funnel;

async fn newsletter_consent_states(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ContactConsent>> {
    let mut addresses = std::collections::HashSet::new();
    Ok(ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::purpose.eq(ConsentPurpose::Newsletter.key()),
        )
        .order_by(ContactConsent::id.desc())
        .get()
        .await?
        .into_iter()
        .filter(|row| addresses.insert(row.authorized_address.clone()))
        .collect())
}

pub async fn current_consent(
    firm_id: i64,
    contact_id: i64,
    purpose: ConsentPurpose,
) -> laravel::Result<Option<ContactConsent>> {
    if purpose == ConsentPurpose::Newsletter {
        let states = newsletter_consent_states(firm_id, contact_id).await?;
        let active = states.iter().position(|consent| consent.status == "active");
        return Ok(states.into_iter().nth(active.unwrap_or_default()));
    }
    ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::purpose.eq(purpose.key()),
        )
        .order_by(ContactConsent::id.desc())
        .first()
        .await
}

pub async fn revoke(user: &User, contact: Contact, purpose: ConsentPurpose) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(contact.firm_id)
            .bind(contact.id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let id = contact.id;
        let grants = revocable_grants(user, &contact, purpose).await?;
        if grants.is_empty() {
            return Ok(());
        }
        let disposition = revocation_disposition(contact.firm_id, id, purpose).await?;
        let now = laravel::now();
        for previous in grants {
            revoke_grant(tx, user, &contact, (purpose, disposition), previous, &now).await?;
        }
        record_activity(
            Some(contact.firm_id),
            Some(user.id),
            "contact.consent_revoked",
            Some("contact"),
            Some(id),
            json!({ "purpose": purpose.key(), "disposition": disposition }),
        )
        .await?;
        Ok(())
    })
    .await
}

/// The active grants of `purpose`, after the actor is authorized to revoke it (404 when there is none on record).
async fn revocable_grants(
    user: &User,
    contact: &Contact,
    purpose: ConsentPurpose,
) -> laravel::Result<Vec<ContactConsent>> {
    let states = if purpose == ConsentPurpose::Newsletter {
        newsletter_consent_states(contact.firm_id, contact.id).await?
    } else {
        current_consent(contact.firm_id, contact.id, purpose)
            .await?
            .into_iter()
            .collect()
    };
    let Some(previous) = states.first() else {
        return Err(laravel::abort(404));
    };
    user.authorize(ContactConsentPolicy::revoke, previous).await?;
    Ok(states.into_iter().filter(|row| row.status == "active").collect())
}

/// Retention follows the facts (a won matter or a linked case), not the contact type.
async fn revocation_disposition(
    firm_id: i64,
    contact_id: i64,
    purpose: ConsentPurpose,
) -> laravel::Result<Option<&'static str>> {
    if purpose != ConsentPurpose::ServiceSensitiveData {
        return Ok(None);
    }
    Ok(Some(
        if crm_funnel::has_proceedings_ground(firm_id, contact_id).await? {
            "retained_art_11_ii_d"
        } else {
            "cleared"
        },
    ))
}

/// Records the revocation of one grant, opts the WhatsApp thread out and clears the summaries when the retention
/// ground is gone.
async fn revoke_grant(
    tx: &mut db::Transaction<'_>,
    user: &User,
    contact: &Contact,
    (purpose, disposition): (ConsentPurpose, Option<&'static str>),
    previous: ContactConsent,
    now: &laravel::time::ZonedDateTime,
) -> laravel::Result<()> {
    let id = contact.id;
    let revocation = create!(ContactConsent {
        firm_id: contact.firm_id,
        contact_id: id,
        purpose: purpose.key(),
        status: "revoked",
        authorized_address: previous.authorized_address,
        text_version: previous.text_version,
        text_hash: previous.text_hash,
        recorded_at: now.clone(),
        channel: "staff",
        recorded_by_id: Some(user.id),
        revoked_at: Some(now.clone()),
        grant_id: Some(previous.id),
        disposition: disposition.map(str::to_owned),
    })
    .await?;

    if purpose == ConsentPurpose::WhatsappMessaging {
        opt_out_whatsapp(tx, contact, now).await?;
    }
    if disposition == Some("cleared") {
        clear_contact_text(tx, contact, revocation.id, now).await?;
    }
    Ok(())
}

async fn opt_out_whatsapp(
    tx: &mut db::Transaction<'_>,
    contact: &Contact,
    now: &laravel::time::ZonedDateTime,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE whatsapp_threads
                     SET opted_out_at = COALESCE(opted_out_at, $1), updated_at = $1
                     WHERE firm_id = $2 AND contact_id = $3",
    )
    .bind(now.timestamp())
    .bind(contact.firm_id)
    .bind(contact.id)
    .update()
    .await?;
    Ok(())
}

/// Clears the contact's free text and its interaction summaries; the trigger accepts the second write only while
/// the revocation id is set.
async fn clear_contact_text(
    tx: &mut db::Transaction<'_>,
    contact: &Contact,
    revocation_id: i64,
    now: &laravel::time::ZonedDateTime,
) -> laravel::Result<()> {
    let id = contact.id;
    tx.query("UPDATE contacts SET subject = NULL, description = NULL, updated_at = $1 WHERE firm_id = $2 AND id = $3")
        .bind(now.timestamp())
        .bind(contact.firm_id)
        .bind(id)
        .update()
        .await?;
    tx.query("SELECT set_config('actaz.contact_interaction_revocation', $1, true)")
        .bind(revocation_id.to_string())
        .statement()
        .await?;
    tx.query(
        "UPDATE contact_interactions SET summary = NULL, summary_cleared_by_id = $1
                     WHERE firm_id = $2 AND contact_id = $3 AND summary IS NOT NULL",
    )
    .bind(revocation_id)
    .bind(contact.firm_id)
    .bind(id)
    .update()
    .await?;
    tx.query("SELECT set_config('actaz.contact_interaction_revocation', '', true)")
        .statement()
        .await?;
    Ok(())
}
