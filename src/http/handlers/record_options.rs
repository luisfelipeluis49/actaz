//! Options for the form fields that pick a case or a contact (#398): the person types what they remember of it, and
//! the form keeps its id. Both lists use one search, so they match and order alike.

use laravel::auth::Authenticated;
use laravel::db::{self, Builder, Condition, IntoExpr, col};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{Contact, ContactPolicy, LegalCase, LegalCasePolicy, User};
use crate::support::cnj::CnjNumber;
use crate::support::municipalities::Municipality;

const MAX_OPTIONS: u64 = 20;
/// No title or name is longer.
const MAX_LETTERS: usize = 255;

pub fn routes(route: &mut Router) {
    route.get("/erp/opcoes/processos", cases);
    route.get("/erp/opcoes/contatos", contacts);
    route.get("/erp/opcoes/municipios", municipalities);
}

#[laravel::query]
pub struct OptionFilters {
    pub q: Option<String>,
}

impl OptionFilters {
    /// The text is cut, not validated: `Query` drops a field that fails its rules, and then a text that is too long
    /// would be answered with the most recent records.
    fn typed(self) -> String {
        let typed = self.q.unwrap_or_default();
        typed.trim().chars().take(MAX_LETTERS).collect()
    }
}

#[derive(Serialize)]
struct RecordOption {
    id: i64,
    label: String,
    /// What tells two records with the same label apart.
    detail: Option<String>,
    /// Cases only.
    #[serde(skip_serializing_if = "Option::is_none")]
    is_sealed: Option<bool>,
}

#[derive(db::FromRow)]
struct CaseMatch {
    id: i64,
    client: Option<String>,
}

#[derive(db::FromRow)]
struct ContactMatch {
    id: i64,
    name: String,
    email: Option<String>,
    phone: Option<String>,
}

pub async fn cases(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<OptionFilters>,
) -> laravel::Result<impl IntoResponse> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(LegalCasePolicy::view_any, firm_id).await?;

    let typed = filters.typed();
    let matches: Vec<CaseMatch> = best_matches(searchable_cases(user.id, firm_id, &typed)?, &typed).await?;
    let ids: Vec<i64> = matches.iter().map(|found| found.id).collect();
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user.id, firm_id) & LegalCase::id.is_in(ids))
        .get()
        .await?;
    let options = matches.into_iter().filter_map(|found| {
        let case = cases.iter().find(|case| case.id == found.id)?;
        Some(case_option(case, found.client))
    });
    Ok(answer(options.collect()))
}

pub async fn contacts(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<OptionFilters>,
) -> laravel::Result<impl IntoResponse> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ContactPolicy::view_any, ctx.firm.id).await?;

    let typed = filters.typed();
    let matches: Vec<ContactMatch> = best_matches(searchable_contacts(ctx.firm.id), &typed).await?;
    let options = matches.into_iter().map(|contact| RecordOption {
        id: contact.id,
        label: contact.name,
        detail: contact.email.or(contact.phone),
        is_sealed: None,
    });
    Ok(answer(options.collect()))
}

/// The cities of Brazil for an address, by their IBGE code. Nothing without letters: there is no "most recent" city.
pub async fn municipalities(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<OptionFilters>,
) -> laravel::Result<impl IntoResponse> {
    FirmContext::resolve_for_user(&user).await?;
    let typed = filters.typed();
    let found = if typed.is_empty() {
        Vec::new()
    } else {
        Municipality::search(&typed, MAX_OPTIONS as usize)
    };
    let options = found.into_iter().filter_map(|city| {
        Some(RecordOption {
            id: city.code.parse().ok()?,
            label: city.label(),
            detail: None,
            is_sealed: None,
        })
    });
    Ok(answer(options.collect()))
}

fn case_option(case: &LegalCase, client: Option<String>) -> RecordOption {
    let text = case.text();
    let detail: Vec<String> = [text.case_number, client].into_iter().flatten().collect();
    RecordOption {
        id: case.id,
        label: text.title,
        detail: (!detail.is_empty()).then(|| detail.join(" · ")),
        is_sealed: Some(case.is_sealed),
    }
}

fn answer(options: Vec<RecordOption>) -> impl IntoResponse {
    Json(json!({ "options": options })).with_header("cache-control", "private, no-store")
}

/// The cases the user may see, by title, client and number. The database holds only the ciphertext of a sealed case's
/// title and number, so that one is found by its client or by the whole number, through the blind index, as on the
/// case list.
fn searchable_cases(user_id: i64, firm_id: i64, typed: &str) -> laravel::Result<Builder> {
    let number = CnjNumber::parse(typed).ok();
    let exact = number
        .map(|number| LegalCase::cnj_condition(firm_id, &number))
        .transpose()?;
    let found_by = db::raw!(
        "concat_ws(' ', CASE WHEN NOT legal_cases.is_sealed THEN legal_cases.title END, contacts.name,
            legal_cases.case_number, regexp_replace(legal_cases.case_number, '[^0-9]', '', 'g'))"
    );
    let client = col("contacts.id").eq(col("legal_cases.contact_id")) & col("contacts.firm_id").eq(firm_id);

    Ok(db::table("legal_cases")
        .left_join("contacts", client)
        .filter(LegalCase::visible_to(user_id, firm_id))
        .select((
            "legal_cases.id",
            "contacts.name as client",
            "legal_cases.updated_at as recent_at",
            found_by.alias("found_by"),
            db::any(exact).into_expr().alias("exact"),
        )))
}

/// The firm's contacts, by name, e-mail and phone. Never by CPF or CNPJ: the text travels in the address, and an answer
/// would tell whose number it is. An anonymised contact is not offered.
fn searchable_contacts(firm_id: i64) -> Builder {
    let found_by = db::raw!("concat_ws(' ', name, email, phone, regexp_replace(phone, '[^0-9]', '', 'g'))");

    db::table("contacts")
        .filter(Contact::firm_id.eq(firm_id) & Contact::anonymized_at.is_null())
        .select((
            "id",
            "name",
            "email",
            "phone",
            "created_at as recent_at",
            found_by.alias("found_by"),
            db::any(None::<Condition>).into_expr().alias("exact"),
        ))
}

/// The `records` with every word typed somewhere in `found_by`, or with `exact` true. First the ones that begin with
/// the typed text, then the ones with a word that does, then the rest, the most recent first in each group. Nothing
/// typed gives the most recent ones, straight from the index.
async fn best_matches<T: db::FromRow>(records: Builder, typed: &str) -> laravel::Result<Vec<T>> {
    let mut matches = db::table(db::sub(records, "records"));
    if !typed.is_empty() {
        let every_word = db::all(typed.split_whitespace().map(has_word));
        let rank = db::raw!(
            "CASE strpos(' ' || funnel_stage_name_key(found_by), ' ' || funnel_stage_name_key({typed}))
                WHEN 1 THEN 0 WHEN 0 THEN 2 ELSE 1 END"
        );
        matches = matches.filter(col("exact").eq(true) | every_word).order_by(rank);
    }
    matches
        .order_by(col("recent_at").desc())
        .order_by(col("id").desc())
        .limit(MAX_OPTIONS)
        .get()
        .await
}

/// A number also counts without its punctuation (CNJ, phone).
fn has_word(word: &str) -> Condition {
    match digits_of(word) {
        Some(digits) => contains(word) | contains(&digits),
        None => contains(word),
    }
}

/// Without accents or case: `funnel_stage_name_key` is the database's function for that.
fn contains(text: &str) -> Condition {
    db::raw!("strpos(funnel_stage_name_key(found_by), funnel_stage_name_key({text})) > 0").into()
}

/// The digits of a word that is only a number and its punctuation, such as `4520-42.2024` or `(11)`.
fn digits_of(word: &str) -> Option<String> {
    let is_number = word.chars().all(|c| c.is_ascii_digit() || ".-/()+".contains(c));
    let digits: String = word.chars().filter(char::is_ascii_digit).collect();
    (is_number && !digits.is_empty()).then_some(digits)
}
