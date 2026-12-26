//! Who writes from the number of a conversation (#519, ADR 0060). A number can get another owner. The contact that is linked
//! to the conversation counts for everything sent automatically only while the number is theirs: it is the phone of the
//! contact, or staff merged the person with this number into the contact and the phone has not changed since.

use laravel::db::{self, Transaction};
use laravel::model::update;

use crate::models::{Contact, WhatsappThread, record_activity};
use crate::services::contact_match_keys;
use crate::support::blind_index::ContactMatchKind;
use crate::support::lenient_encrypted::LenientEncrypted;

use super::assistant;
use super::webhook::{contact_whatsapp_phone, sender_whatsapp_phone};

/// The contact of a conversation, seen from the number that writes in it.
pub enum Link {
    /// Linked to nobody, or to somebody who was erased.
    Nobody,
    Current(Box<Contact>),
    /// Staff still find the conversation at this contact, but who writes now is unknown.
    Left(i64),
    /// No key opens the number of the conversation (#519). Nothing counts as the contact's, and nothing is forgotten: the
    /// number comes back with the next message.
    Unknown,
}

pub async fn link(thread: &WhatsappThread) -> laravel::Result<Link> {
    let Some(contact_id) = thread.contact_id else {
        return Ok(Link::Nobody);
    };
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(thread.firm_id) & Contact::id.eq(contact_id) & Contact::anonymized_at.is_null())
        .first()
        .await?;
    let Some(contact) = contact else {
        return Ok(Link::Nobody);
    };
    let Ok(phone) = thread.read_phone() else {
        return Ok(Link::Unknown);
    };
    let is_theirs = contact
        .phone
        .as_deref()
        .is_some_and(|typed| is_same_number(typed, phone));
    if is_theirs || confirmed_by_merge(thread, phone, contact_id).await? {
        return Ok(Link::Current(Box::new(contact)));
    }
    Ok(Link::Left(contact_id))
}

/// The linked contact while the number is theirs.
pub async fn current_contact(thread: &WhatsappThread) -> laravel::Result<Option<Contact>> {
    Ok(match link(thread).await? {
        Link::Current(contact) => Some(*contact),
        Link::Nobody | Link::Left(_) | Link::Unknown => None,
    })
}

/// The conversations of a contact whose number is theirs, the latest first.
pub async fn current_threads(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<WhatsappThread>> {
    let threads = WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id) & WhatsappThread::contact_id.eq(Some(contact_id)))
        .order_by(WhatsappThread::last_message_at.desc())
        .order_by(WhatsappThread::id.desc())
        .get()
        .await?;
    let mut current = Vec::with_capacity(threads.len());
    for thread in threads {
        if current_contact(&thread).await?.is_some() {
            current.push(thread);
        }
    }
    Ok(current)
}

/// Compares a phone that people typed with the number of a conversation. The ninth digit makes no difference.
pub fn is_same_number(typed: &str, sender: &str) -> bool {
    let number = contact_whatsapp_phone(typed);
    !number.is_empty() && number == sender_whatsapp_phone(sender)
}

pub enum PhoneMatch {
    None,
    Single(Box<Contact>),
    Ambiguous,
}

/// Finds the contact of a sender, also when the contact has the ninth digit and the number of Meta does not (#519).
pub async fn find_contact_by_phone(firm_id: i64, sender: &str) -> laravel::Result<PhoneMatch> {
    let comparable = sender_whatsapp_phone(sender);
    if comparable.is_empty() {
        return Ok(PhoneMatch::None);
    }
    let hit_ids = contact_match_keys::lookup_db(firm_id, ContactMatchKind::PhoneWa, &comparable).await?;
    if hit_ids.is_empty() {
        return Ok(PhoneMatch::None);
    }
    let contacts = Contact::query()
        .filter(
            Contact::firm_id.eq(firm_id)
                & Contact::id.is_in(hit_ids)
                & Contact::anonymized_at.is_null()
                & Contact::phone.is_not_null(),
        )
        .order_by(Contact::id.asc())
        .get()
        .await?;
    let mut matches = contacts.into_iter().filter(|contact| {
        contact
            .phone
            .as_deref()
            .is_some_and(|typed| is_same_number(typed, sender))
    });
    Ok(match (matches.next(), matches.next()) {
        (None, _) => PhoneMatch::None,
        (Some(contact), None) => PhoneMatch::Single(Box::new(contact)),
        (Some(_), Some(_)) => PhoneMatch::Ambiguous,
    })
}

/// Staff merged the person with this number into the contact (`crm.contact.merged` names the conversations). It holds until
/// the phone of the contact changes, and not when the number is the phone of somebody else by now.
async fn confirmed_by_merge(thread: &WhatsappThread, phone: &str, contact_id: i64) -> laravel::Result<bool> {
    let (firm_id, thread_id) = (thread.firm_id, thread.id);
    let confirmed = db::query!(
        "SELECT EXISTS (
             SELECT 1 FROM activity_log said
             WHERE said.firm_id = {firm_id} AND said.action = 'crm.contact.merged' AND said.subject_id = {contact_id}
               AND said.metadata::jsonb -> 'confirmed_whatsapp_threads' @> to_jsonb({thread_id}::bigint)
               AND NOT EXISTS (
                   SELECT 1 FROM activity_log changed
                   WHERE changed.firm_id = {firm_id} AND changed.action = 'contact.updated'
                     AND changed.subject_id = {contact_id} AND changed.id > said.id
                     AND changed.metadata::jsonb -> 'fields' @> to_jsonb('phone'::text)))"
    )
    .scalar::<bool>()
    .await?;
    if confirmed != Some(true) {
        return Ok(false);
    }
    let owner = find_contact_by_phone(firm_id, phone).await?;
    Ok(matches!(owner, PhoneMatch::None))
}

/// Notes once that the number left the contact and makes the conversation wait for a person. What the contact told the
/// assistant is forgotten in the same transaction: the next person must not read it, and has not seen the privacy notice.
pub(super) async fn note_left(
    thread: &mut WhatsappThread,
    contact_id: i64,
    profile_name: Option<&str>,
) -> laravel::Result<()> {
    let name = profile_name.map(str::trim).filter(|name| !name.is_empty());
    db::transaction(async |tx| {
        lock_thread(tx, thread).await?;
        if is_noted(thread, contact_id).await? {
            return Ok(());
        }
        record_left(tx, thread, contact_id).await?;
        update!(thread {
            ai_intake_state_encrypted: LenientEncrypted::default(),
            contact_name_encrypted: name.map(str::to_string),
        })
        .await?;
        assistant::release_window_answer(thread.firm_id, thread.id).await?;
        assistant::mark_waiting(thread.firm_id, thread).await?;
        Ok(())
    })
    .await
}

async fn lock_thread(tx: &mut Transaction<'_>, thread: &WhatsappThread) -> laravel::Result<()> {
    tx.query("SELECT id FROM whatsapp_threads WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(thread.firm_id)
        .bind(thread.id)
        .scalar::<i64>()
        .await?;
    Ok(())
}

async fn record_left(tx: &mut Transaction<'_>, thread: &WhatsappThread, contact_id: i64) -> laravel::Result<()> {
    let last = tx
        .query("SELECT COALESCE(max(id), 0) FROM whatsapp_messages WHERE firm_id = $1 AND thread_id = $2")
        .bind(thread.firm_id)
        .bind(thread.id)
        .scalar::<i64>()
        .await?;
    record_activity(
        Some(thread.firm_id),
        None,
        "whatsapp.thread.number_left",
        Some("whatsapp_thread"),
        Some(thread.id),
        serde_json::json!({ "contact_id": contact_id, "last_message_id": last }),
    )
    .await?;
    Ok(())
}

/// Noted since the phone of the contact changed the last time.
async fn is_noted(thread: &WhatsappThread, contact_id: i64) -> laravel::Result<bool> {
    let (firm_id, thread_id) = (thread.firm_id, thread.id);
    let noted = db::query!(
        "SELECT EXISTS (
             SELECT 1 FROM activity_log said
             WHERE said.firm_id = {firm_id} AND said.action = 'whatsapp.thread.number_left'
               AND said.subject_id = {thread_id} AND (said.metadata::jsonb ->> 'contact_id')::bigint = {contact_id}
               AND NOT EXISTS (
                   SELECT 1 FROM activity_log changed
                   WHERE changed.firm_id = {firm_id} AND changed.action = 'contact.updated'
                     AND changed.subject_id = {contact_id} AND changed.id > said.id
                     AND changed.metadata::jsonb -> 'fields' @> to_jsonb('phone'::text)))"
    )
    .scalar::<bool>()
    .await?;
    Ok(noted == Some(true))
}

/// The first point at which the number left the contact; messages without a contact after it are not theirs.
pub(super) async fn first_departure(thread: &WhatsappThread, contact_id: i64) -> laravel::Result<Option<i64>> {
    let (firm_id, thread_id) = (thread.firm_id, thread.id);
    let first = db::query!(
        "SELECT min((metadata::jsonb ->> 'last_message_id')::bigint) FROM activity_log
         WHERE firm_id = {firm_id} AND action = 'whatsapp.thread.number_left' AND subject_id = {thread_id}
           AND (metadata::jsonb ->> 'contact_id')::bigint = {contact_id}"
    )
    .scalar::<Option<i64>>()
    .await?;
    Ok(first.flatten())
}

/// Gives the messages since the number left its contact to `lead`. The conversation stays with the old contact for staff.
pub(super) async fn give_new_messages_to(thread: &WhatsappThread, lead: i64) -> laravel::Result<()> {
    let Some(old_contact) = thread.contact_id else {
        return Ok(());
    };
    let since = first_departure(thread, old_contact).await?.unwrap_or(i64::MAX);
    db::query!(
        "UPDATE whatsapp_messages SET contact_id = {lead}
         WHERE firm_id = {thread.firm_id} AND thread_id = {thread.id} AND contact_id IS NULL AND id > {since}"
    )
    .update()
    .await?;
    Ok(())
}

/// Whose message it is when the firm writes in the conversation now: the linked contact's or, when the number left them,
/// that of the person who was captured from it since.
pub(super) async fn message_owner(thread: &WhatsappThread) -> laravel::Result<Option<i64>> {
    let old_contact = match link(thread).await? {
        Link::Current(contact) => return Ok(Some(contact.id)),
        Link::Nobody | Link::Unknown => return Ok(None),
        Link::Left(contact_id) => contact_id,
    };
    let since = first_departure(thread, old_contact).await?.unwrap_or(i64::MAX);
    db::query!(
        "SELECT contact_id FROM whatsapp_messages
         WHERE firm_id = {thread.firm_id} AND thread_id = {thread.id} AND id > {since}
           AND contact_id IS NOT NULL AND contact_id <> {old_contact}
         ORDER BY id DESC LIMIT 1"
    )
    .scalar::<i64>()
    .await
}

/// The conversations that count for `target_id` once `source_id` is merged into it: those of the source, and those of the
/// target whose number left it and is the phone of the source. A number that no key opens confirms nothing.
pub async fn confirmed_by_merging(firm_id: i64, source_id: i64, target_id: i64) -> laravel::Result<Vec<i64>> {
    let mut confirmed: Vec<i64> = current_threads(firm_id, source_id)
        .await?
        .iter()
        .map(|thread| thread.id)
        .collect();
    let source = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(source_id))
        .first()
        .await?;
    let Some(phone) = source.and_then(|contact| contact.phone) else {
        return Ok(confirmed);
    };
    let of_target = WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id) & WhatsappThread::contact_id.eq(Some(target_id)))
        .get()
        .await?;
    let of_target = of_target
        .iter()
        .filter(|thread| thread.read_phone().is_ok_and(|sender| is_same_number(&phone, sender)));
    confirmed.extend(of_target.map(|thread| thread.id));
    Ok(confirmed)
}
