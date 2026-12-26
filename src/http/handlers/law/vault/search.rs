//! The documents that the Ctrl+K search offers (#519). Titles are ciphertext, so they are decrypted here and
//! compared in memory. Who sees which document is the rule of the Vault's list. A hit is not logged as a view of the
//! document: opening it goes to the Vault page, and that is logged there. The titles shown from a sealed case are logged
//! for that case, once for each search (ADR 0095).

use laravel::db;

use super::document_row_is_visible;
use super::index::load_viewable_case;
use crate::models::sealed_case_view::{SURFACE_SEARCH, SealedCaseView};
use crate::models::{LegalCase, User, VaultDocument, VaultDocumentPolicy};
use crate::services::vault;
use crate::support::lenient_encrypted::report_unreadable;
use crate::support::search::search_key;

/// Titles read at a time.
const BATCH: u64 = 500;

pub(crate) struct DocumentHit {
    pub id: i64,
    pub title: String,
    /// The case it belongs to, as the Vault's list names it.
    pub case_label: Option<String>,
}

/// What a search found.
#[derive(Default)]
pub(crate) struct FoundDocuments {
    pub hits: Vec<DocumentHit>,
    /// At least one document of this person has a title that no key opens, so nobody knows whether it matches (#519).
    pub has_unreadable_titles: bool,
}

#[derive(db::FromRow)]
struct TitleRow {
    id: i64,
    data_key_encrypted: String,
    title_encrypted: String,
}

/// The newest `limit` documents with every one of the `words` in the title.
pub(crate) async fn find_by_title(
    user: &User,
    firm_id: i64,
    words: &[String],
    limit: usize,
) -> laravel::Result<FoundDocuments> {
    let mut found = FoundDocuments::default();
    let mut sealed_cases: Vec<LegalCase> = Vec::new();
    if words.is_empty() || !VaultDocumentPolicy::view(user, &firm_id).await {
        return Ok(found);
    }
    let keys: Vec<String> = words.iter().map(|word| search_key(word)).collect();
    let mut before = i64::MAX;
    while found.hits.len() < limit {
        let rows = titles_before(user, firm_id, before).await?;
        let Some(oldest) = rows.last().map(|row| row.id) else {
            break;
        };
        before = oldest;
        let (matches, unreadable) = matching(firm_id, rows, &keys);
        found.has_unreadable_titles = found.has_unreadable_titles || any_visible(user, firm_id, unreadable).await?;
        for (id, title) in matches {
            if found.hits.len() == limit {
                break;
            }
            let Some((document, legal_case)) = hit(user, firm_id, id, title).await? else {
                continue;
            };
            found.hits.push(document);
            sealed_cases.extend(legal_case.filter(|legal_case| legal_case.is_sealed));
        }
    }
    log_sealed_cases(user, sealed_cases).await?;
    Ok(found)
}

/// One entry for each sealed case, however many of its titles were shown.
async fn log_sealed_cases(user: &User, mut sealed_cases: Vec<LegalCase>) -> laravel::Result<()> {
    sealed_cases.sort_unstable_by_key(|legal_case| legal_case.id);
    sealed_cases.dedup_by_key(|legal_case| legal_case.id);
    for legal_case in &sealed_cases {
        SealedCaseView::record(user.id, legal_case, SURFACE_SEARCH).await?;
    }
    Ok(())
}

async fn titles_before(user: &User, firm_id: i64, before: i64) -> laravel::Result<Vec<TitleRow>> {
    let visible_cases = LegalCase::query()
        .filter(LegalCase::disclosure_visibility(user.id, firm_id))
        .select_column(LegalCase::id);
    db::table("vault_documents")
        .filter(
            VaultDocument::firm_id.eq(firm_id)
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null()
                & VaultDocument::id.lt(before)
                & (VaultDocument::legal_case_id.is_null() | VaultDocument::legal_case_id.is_in(visible_cases)),
        )
        .select(["id", "data_key_encrypted", "title_encrypted"])
        .order_by(VaultDocument::id.desc())
        .limit(BATCH)
        .get::<TitleRow>()
        .await
}

/// The rows with every key in the title, and the IDs of those whose title cannot be read.
fn matching(firm_id: i64, rows: Vec<TitleRow>, keys: &[String]) -> (Vec<(i64, String)>, Vec<i64>) {
    let (mut found, mut unreadable) = (Vec::new(), Vec::new());
    for row in rows {
        let Ok(title) = vault::title_of(firm_id, row.id, &row.data_key_encrypted, &row.title_encrypted) else {
            report_unreadable("vault_documents", row.id);
            unreadable.push(row.id);
            continue;
        };
        let key = search_key(&title);
        if keys.iter().all(|word| key.contains(word)) {
            found.push((row.id, title));
        }
    }
    (found, unreadable)
}

/// Whether this person may see one of the documents. A document they may not see is not even hinted at.
async fn any_visible(user: &User, firm_id: i64, ids: Vec<i64>) -> laravel::Result<bool> {
    for id in ids {
        if hit(user, firm_id, id, String::new()).await?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The document as a result with its case, if this person may see it.
async fn hit(
    user: &User,
    firm_id: i64,
    id: i64,
    title: String,
) -> laravel::Result<Option<(DocumentHit, Option<LegalCase>)>> {
    let document = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(id))
        .first()
        .await?;
    let Some(document) = document else {
        return Ok(None);
    };
    let legal_case = load_viewable_case(user, firm_id, document.legal_case_id).await?;
    if !document_row_is_visible(document.legal_case_id, legal_case.as_ref()) || !document.is_visible_to(user).await? {
        return Ok(None);
    }
    let case_label = legal_case.as_ref().map(|legal_case| {
        let text = legal_case.text();
        text.case_number.unwrap_or(text.title)
    });
    Ok(Some((DocumentHit { id, title, case_label }, legal_case)))
}
