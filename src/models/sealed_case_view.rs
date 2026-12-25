//! Append-only log of who opened a sealed case's own pages (#99, ADR 0017). `docs/domain/sealed-cases.md`.
//!
//! A row holds ids, a surface name and a timestamp: never case text. A database trigger rejects `UPDATE` and
//! `DELETE`, except the two writes of #105 (ADR 0019), allowed only inside a transaction that set `actaz.erasure`:
//! the pseudonymization of a removed user (`services::member_removal`) and the expiry run by the
//! retention job (`services::retention`): 5 years after the view or after the case's final archiving, whichever is
//! later (#81 F5). The ids are plain columns, not foreign keys, so the log never blocks deleting a user or a case.

use std::collections::HashMap;

use laravel::auth::policy;
use laravel::model::{create, model};
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{LegalCase, LegalCasePolicy, User};
use crate::support::pseudonym::readable_name;

#[model]
pub struct SealedCaseView {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    /// The viewer, until they are removed from the firm; then `None` and [`SealedCaseView::user_pseudonym`] is set.
    pub user_id: Option<i64>,
    /// `usuario_removido_<uuid>` once the viewer was removed (#105). The same value for all of that person's rows.
    pub user_pseudonym: Option<String>,
    /// One of the `SURFACE_*` constants.
    pub surface: String,
    pub viewed_at: Timestamp,
}

/// The dossier (`law::cases::show`).
pub const SURFACE_DOSSIER: &str = "dossier";
/// The case edit form (`law::cases::edit`).
pub const SURFACE_CASE_EDIT: &str = "case_edit";
/// A deadline page (`law::deadline_details::show`, #29).
pub const SURFACE_DEADLINE: &str = "deadline";
/// A filing-proof download (`law::filing_proofs::show`, #29).
pub const SURFACE_FILING_PROOF: &str = "filing_proof";
/// A publication page (`law::publications::show`, #27).
pub const SURFACE_PUBLICATION: &str = "publication";
/// A publication review page (`law::publication_reviews::show`, #91).
pub const SURFACE_PUBLICATION_REVIEW: &str = "publication_review";

/// Conflict-screening results that disclose details from a sealed case.
pub const SURFACE_CRM_CONFLICTS: &str = "crm_conflicts";
/// Time entry pages and reports that disclose an authorized sealed case.
pub const SURFACE_TIMESHEET: &str = "timesheet";
/// An authorized receipt download for a case expense (#44).
pub const SURFACE_CASE_EXPENSE_RECEIPT: &str = "case_expense_receipt";
/// Vault documents, including filing proofs, linked to a visible sealed case.
pub const SURFACE_VAULT: &str = "vault_document";
/// Titles of Vault documents that the Ctrl+K search showed (ADR 0095).
pub const SURFACE_SEARCH: &str = "search";

/// How many of the latest views the confidentiality panel shows.
pub const PANEL_LIMIT: u64 = 50;

impl SealedCaseView {
    /// Logs one view of `legal_case` by `user_id`: a single insert, and nothing at all for an unsealed case.
    /// Call it once per page, after the visibility and policy checks passed.
    pub async fn record(user_id: i64, legal_case: &LegalCase, surface: &'static str) -> laravel::Result<()> {
        if !legal_case.is_sealed {
            return Ok(());
        }
        Self::record_disclosure(legal_case.firm_id, legal_case.id, user_id, surface).await
    }

    /// Records a disclosure after a query has verified that the case is sealed and visible.
    ///
    /// This checks nothing itself. The caller has read the case through `LegalCase::visible_to` or
    /// `disclosure_visibility` for this user and firm, and has seen `is_sealed`. Otherwise use [`Self::record`].
    pub async fn record_disclosure(
        firm_id: i64,
        legal_case_id: i64,
        user_id: i64,
        surface: &'static str,
    ) -> laravel::Result<()> {
        create!(SealedCaseView {
            firm_id,
            legal_case_id,
            user_id: Some(user_id),
            surface: surface.to_string(),
            viewed_at: laravel::now().timestamp(),
        })
        .await?;
        Ok(())
    }

    /// The latest views of a case, newest first, with the viewer's name. Only for a case the user may see.
    pub async fn latest_for(legal_case: &LegalCase) -> laravel::Result<Vec<ViewLogRow>> {
        let views = SealedCaseView::query()
            .filter(SealedCaseView::firm_id.eq(legal_case.firm_id) & SealedCaseView::legal_case_id.eq(legal_case.id))
            .order_by(SealedCaseView::viewed_at.desc())
            .order_by(SealedCaseView::id.desc())
            .limit(PANEL_LIMIT)
            .get()
            .await?;
        let mut ids: Vec<i64> = views.iter().filter_map(|v| v.user_id).collect();
        ids.sort_unstable();
        ids.dedup();
        let names: HashMap<i64, String> = if ids.is_empty() {
            HashMap::new()
        } else {
            User::query()
                .filter(User::id.is_in(ids))
                .get()
                .await?
                .into_iter()
                .map(|u| (u.id, u.name))
                .collect()
        };
        Ok(views
            .into_iter()
            .map(|v| ViewLogRow {
                user_name: v
                    .user_id
                    .and_then(|id| names.get(&id).cloned())
                    .or_else(|| v.user_pseudonym.as_deref().map(readable_name)),
                surface: v.surface,
                viewed_at: v.viewed_at,
            })
            .collect())
    }
}

#[derive(Serialize)]
pub struct ViewLogRow {
    pub user_name: Option<String>,
    pub surface: String,
    pub viewed_at: Timestamp,
}

pub struct SealedCaseViewPolicy;

/// Reading a case's view log: whoever may see the case (`LegalCasePolicy::view`). Nobody edits or deletes it.
#[policy]
impl SealedCaseViewPolicy {
    pub async fn view_for_case(user: &User, legal_case: &LegalCase) -> bool {
        LegalCasePolicy::view(user, legal_case).await
    }
}
