//! The server side of Ctrl+K (#519): cases, contacts and Vault documents that the person may see, a few of each.
//! The text typed travels in the body, so that it is in no address or access log, and nothing here writes it.

use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::json;

use crate::http::handlers::law::vault::find_by_title;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::contact::contact_names;
use crate::models::legal_case::search_condition;
use crate::models::{Contact, ContactPolicy, LegalCase, LegalCasePolicy, User};
use crate::support::search::{digits_of, like_literal, words};

const PER_GROUP: usize = 5;
const MIN_LETTERS: usize = 2;
const MAX_LETTERS: usize = 100;

pub fn routes(route: &mut Router) {
    route
        .post("/erp/busca", search)
        .middleware(Throttle::per_minute(60).bucket("erp-search"));
}

#[laravel::input]
#[validate(authenticated)]
pub struct SearchInput {
    pub q: Option<String>,
}

#[derive(Serialize)]
struct Hit {
    label: String,
    detail: Option<String>,
    href: String,
    is_sealed: bool,
}

#[derive(Serialize)]
struct Group {
    id: &'static str,
    label: &'static str,
    items: Vec<Hit>,
}

pub async fn search(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<SearchInput>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let typed = input.q.unwrap_or_default();
    let typed: String = typed.trim().chars().take(MAX_LETTERS).collect();
    let groups = if typed.chars().count() < MIN_LETTERS {
        Vec::new()
    } else {
        groups(&user, ctx.firm.id, &typed).await?
    };
    Ok(Json(json!({ "groups": groups }))
        .with_header("cache-control", "private, no-store")
        .into_response())
}

/// The groups with something in them. A person without a module's permission just gets no group for it.
async fn groups(user: &User, firm_id: i64, typed: &str) -> laravel::Result<Vec<Group>> {
    let words = words(typed);
    let groups = [
        ("processos", "Processos", cases(user, firm_id, typed).await?),
        ("contatos", "Contatos", contacts(user, firm_id, &words).await?),
        ("documentos", "Documentos", documents(user, firm_id, &words).await?),
    ];
    Ok(groups
        .into_iter()
        .filter(|(_, _, items)| !items.is_empty())
        .map(|(id, label, items)| Group { id, label, items })
        .collect())
}

/// What the case list would find.
async fn cases(user: &User, firm_id: i64, typed: &str) -> laravel::Result<Vec<Hit>> {
    if !LegalCasePolicy::view_any(user, firm_id).await {
        return Ok(Vec::new());
    }
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user.id, firm_id))
        .filter(search_condition(firm_id, typed)?)
        .order_by(LegalCase::updated_at.desc())
        .order_by(LegalCase::id.desc())
        .limit(PER_GROUP as u64)
        .get()
        .await?;
    let clients = contact_names(firm_id, cases.iter().filter_map(|case| case.contact_id)).await?;
    let hit = |case: LegalCase| {
        let text = case.text();
        let client = case.contact_id.and_then(|id| clients.get(&id).cloned());
        let detail: Vec<String> = [text.case_number, client].into_iter().flatten().collect();
        Hit {
            label: text.title,
            detail: (!detail.is_empty()).then(|| detail.join(" · ")),
            href: format!("/erp/juridico/cases/{}", case.id),
            is_sealed: case.is_sealed,
        }
    };
    Ok(cases.into_iter().map(hit).collect())
}

/// By name, e-mail and phone. Never by CPF or CNPJ, and an anonymised contact is not offered.
async fn contacts(user: &User, firm_id: i64, words: &[String]) -> laravel::Result<Vec<Hit>> {
    if !ContactPolicy::view_any(user, firm_id).await {
        return Ok(Vec::new());
    }
    let every_word = db::all(words.iter().map(|word| contact_word(word)));
    let contacts = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::anonymized_at.is_null())
        .filter(every_word)
        .order_by(Contact::updated_at.desc())
        .order_by(Contact::id.desc())
        .limit(PER_GROUP as u64)
        .get()
        .await?;
    let hit = |contact: Contact| Hit {
        label: contact.name,
        detail: contact.email.or(contact.phone),
        href: format!("/erp/crm/contacts/{}", contact.id),
        is_sealed: false,
    };
    Ok(contacts.into_iter().map(hit).collect())
}

fn contact_word(word: &str) -> db::Condition {
    let text = like_literal(word);
    let number = digits_of(word).map_or_else(|| text.clone(), |digits| like_literal(&digits));
    db::raw!(
        "(contact_search_key(contacts.name, contacts.email, contacts.phone)
              LIKE '%' || funnel_stage_name_key({text}) || '%'
          OR contact_search_key(contacts.name, contacts.email, contacts.phone)
              LIKE '%' || funnel_stage_name_key({number}) || '%')"
    )
    .into()
}

async fn documents(user: &User, firm_id: i64, words: &[String]) -> laravel::Result<Vec<Hit>> {
    let found = find_by_title(user, firm_id, words, PER_GROUP).await?;
    let hit = |document: crate::http::handlers::law::vault::DocumentHit| Hit {
        label: document.title,
        detail: document.case_label,
        href: format!("/erp/juridico/documentos?documento={}", document.id),
        is_sealed: false,
    };
    Ok(found.into_iter().map(hit).collect())
}
