//! The cases of a client on the client's page (#519).

use laravel::db;
use laravel::inertia::{Props, props};
use serde::Serialize;

use crate::models::{Contact, ContactPolicy, DocumentTemplatePolicy, LegalCase, LegalCasePolicy, User};

const MAX_CASES: u64 = 200;

#[derive(Serialize)]
struct ClientCase {
    id: i64,
    title: String,
    case_number: Option<String>,
    has_unreadable_text: bool,
    status: String,
    is_sealed: bool,
}

/// Only the cases the person may open, open ones first. Nothing says that there are others.
async fn client_cases(user: &User, contact: &Contact) -> laravel::Result<Vec<ClientCase>> {
    Ok(LegalCase::query()
        .filter(LegalCase::contact_id.eq(contact.id) & LegalCase::disclosure_visibility(user.id, contact.firm_id))
        .order_by(db::raw!("(status IN ('closed', 'archived'))"))
        .order_by(LegalCase::updated_at.desc())
        .order_by(LegalCase::id.desc())
        .limit(MAX_CASES)
        .get()
        .await?
        .into_iter()
        .map(client_case)
        .collect())
}

fn client_case(case: LegalCase) -> ClientCase {
    let text = case.text();
    ClientCase {
        id: case.id,
        title: text.title,
        case_number: text.case_number,
        has_unreadable_text: case.has_unreadable_text(),
        status: case.status,
        is_sealed: case.is_sealed,
    }
}

pub(super) async fn case_props(user: &User, contact: &Contact) -> laravel::Result<Props> {
    let firm_id = contact.firm_id;
    let known = contact.anonymized_at.is_none();
    Ok(props! {
        can_view_cases => LegalCasePolicy::view_any(user, firm_id).await,
        client_cases => client_cases(user, contact).await?,
        can_generate_documents => known
            && ContactPolicy::view(user, contact).await
            && DocumentTemplatePolicy::generate(user, &firm_id).await,
    })
}
