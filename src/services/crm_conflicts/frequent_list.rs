//! The list of the frequent opposing parties of a firm: who marked each one, when and why (ADR 0025). The log gets the
//! mark's id and never the name.

use laravel::crypt::{self, Encrypter};
use laravel::db::{self, query};
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::json;

use crate::models::{LegalCase, User, record_activity};
use crate::support::lenient_encrypted::{LenientEncrypted, shown};

use super::frequent::Marks;
use super::{Offer, document_index};

const SUBJECT_TYPE: &str = "FrequentOpposingParty";

#[derive(Serialize)]
pub struct FrequentParty {
    pub id: i64,
    pub name: String,
    pub has_document: bool,
    pub reason: String,
    pub marked_by: String,
    pub marked_on: Date,
}

#[derive(db::FromRow)]
struct Row {
    id: i64,
    name: String,
    has_document: bool,
    reason: LenientEncrypted<String>,
    marked_by: String,
    marked_on: Date,
}

pub async fn frequent_parties(firm_id: i64) -> laravel::Result<Vec<FrequentParty>> {
    let rows = query!(
        "SELECT f.id, f.name, f.document IS NOT NULL AS has_document, f.reason, u.name AS marked_by,
                (f.marked_at AT TIME ZONE 'America/Sao_Paulo')::date AS marked_on
         FROM frequent_opposing_parties f JOIN users u ON u.id = f.marked_by_user_id
         WHERE f.firm_id = {firm_id} ORDER BY lower(f.name), f.id"
    )
    .select_as::<Row>()
    .await?;
    let parties = rows.into_iter().map(|row| FrequentParty {
        id: row.id,
        name: row.name,
        has_document: row.has_document,
        // A reason that no key opens must not hide the mark: then it could not be undone.
        reason: shown(&row.reason, "frequent_opposing_parties", row.id),
        marked_by: row.marked_by,
        marked_on: row.marked_on,
    });
    Ok(parties.collect())
}

/// Marks a name that a check has just offered. A name that is marked already stays as it was.
pub async fn mark_frequent(
    firm_id: i64,
    actor: &User,
    offer: &Offer,
    reason: &str,
    cnpj: Option<&str>,
) -> laravel::Result<()> {
    let (document, index) = match cnpj.or(offer.cnpj.as_deref()) {
        Some(digits) => (
            Some(crypt::encrypt_string(digits)?),
            Some(document_index(firm_id, digits)?),
        ),
        None => (None, None),
    };
    let (name, key, actor_id) = (offer.name.as_str(), offer.key.as_str(), actor.id);
    let reason = crypt::encrypt_string(reason)?;
    let id = query!(
        "INSERT INTO frequent_opposing_parties
             (firm_id, name, name_key, document, document_index, reason, marked_by_user_id)
         VALUES ({firm_id}, {name}, {key}, {document}, {index}, {reason}, {actor_id})
         ON CONFLICT (firm_id, name_key) DO NOTHING RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    if let Some(id) = id {
        log(firm_id, actor, "frequent_party.marked", id).await?;
    }
    Ok(())
}

/// `false` when the firm has no such mark.
pub async fn unmark_frequent(firm_id: i64, actor: &User, id: i64) -> laravel::Result<bool> {
    db::transaction(async |_| {
        let removed = query!("DELETE FROM frequent_opposing_parties WHERE firm_id = {firm_id} AND id = {id}")
            .delete()
            .await?;
        if removed > 0 {
            log(firm_id, actor, "frequent_party.unmarked", id).await?;
        }
        Ok(removed > 0)
    })
    .await
}

async fn log(firm_id: i64, actor: &User, action: &str, id: i64) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(actor.id),
        action,
        Some(SUBJECT_TYPE),
        Some(id),
        json!({}),
    )
    .await?;
    Ok(())
}

/// The marked parties among the opposing parties of a case. The dossier shows the saved status of the last check without
/// running one, and no result is silent about them. It reads the text of this case only, so it says nothing of others, and
/// nothing at all when no key opens that text (#519).
pub async fn marked_in_case(legal_case: &LegalCase) -> laravel::Result<Vec<String>> {
    let Some(text) = legal_case.real_text().ok().and_then(|text| text.opposing_party) else {
        return Ok(Vec::new());
    };
    let encrypter = Encrypter::from_config(&laravel::config().app)?;
    let marks = Marks::load(&encrypter, legal_case.firm_id).await?;
    let found = marks.read(&text, None).marks;
    Ok(found
        .into_iter()
        .filter_map(|id| marks.name(id).map(str::to_owned))
        .collect())
}
