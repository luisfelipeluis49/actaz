use std::collections::HashMap;

use laravel::auth::policy;
use laravel::db;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::firm_context::FirmContext;
use crate::models::opportunity::OpportunityPolicy;
use crate::models::{FirmUser, Profile, User};
use crate::support::lenient_encrypted::{LenientEncrypted, Unreadable};
use crate::support::search::{digits_of, like_literal, words};

#[model]
pub struct Contact {
    pub id: i64,
    pub firm_id: i64,
    pub contact_type: String,
    pub is_company: bool,
    pub is_simples_nacional: Option<bool>,
    pub status: String,
    pub source: String,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    /// Whom to talk to at a company (#519). Personal data of a third person.
    pub contact_person: Option<String>,
    #[default]
    pub timezone: String,
    #[default]
    #[serde(skip)]
    pub subject: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub description: LenientEncrypted<String>,
    pub privacy_acknowledged_at: Option<Timestamp>,
    pub legal_basis: Option<String>,
    pub anonymized_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Contact {
    /// What the client asked for, as intake wrote it down.
    pub fn read_subject(&self) -> Result<Option<&str>, Unreadable> {
        Ok(self.subject.read("contacts", self.id)?.map(String::as_str))
    }

    pub fn read_description(&self) -> Result<Option<&str>, Unreadable> {
        Ok(self.description.read("contacts", self.id)?.map(String::as_str))
    }
}

pub async fn find_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Contact> {
    Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// The names of these contacts of the firm, by id.
pub async fn contact_names(firm_id: i64, ids: impl Iterator<Item = i64>) -> laravel::Result<HashMap<i64, String>> {
    let ids: Vec<i64> = ids.collect();
    Ok(db::table("contacts")
        .select(["id", "name"])
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.is_in(ids))
        .get::<(i64, String)>()
        .await?
        .into_iter()
        .collect())
}

pub async fn can_perform_legal_triage(ctx: &FirmContext) -> laravel::Result<bool> {
    let profile = Profile::find_or_fail(ctx.membership.profile_id).await?;
    Ok(matches!(profile.name.as_str(), "Administrator" | "AutonomousLawyer"))
}

/// Who may make a lead a client: whoever edits contacts and may also move a deal to "Ganho".
pub async fn may_make_client(user: &User, ctx: &FirmContext) -> laravel::Result<bool> {
    Ok(ctx.membership.supervision_kind.is_none()
        && ContactPolicy::create(user, ctx.firm.id).await
        && OpportunityPolicy::manage(user, ctx.firm.id).await
        && can_perform_legal_triage(ctx).await?)
}

pub struct ContactPolicy;

#[policy]
impl ContactPolicy {
    pub async fn erase(user: &User, contact: &Contact) -> bool {
        let Ok(Some(member)) = FirmUser::active_in_firm(user.id, contact.firm_id).await else {
            return false;
        };
        matches!(Profile::find(member.profile_id).await, Ok(Some(profile))
            if matches!(profile.name.as_str(), "Administrator" | "AutonomousLawyer" | "EmployedLawyer"))
    }

    pub async fn view(user: &User, contact: &Contact) -> bool {
        Self::view_any(user, contact.firm_id).await
    }

    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "crm.contacts.view")
            .await
            .unwrap_or(false)
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "crm.contacts.manage")
            .await
            .unwrap_or(false)
    }

    /// Registering and editing need the same permission. An anonymized contact stays as it is.
    pub async fn update(user: &User, contact: &Contact) -> bool {
        contact.anonymized_at.is_none() && Self::create(user, contact.firm_id).await
    }

    /// The whole CPF or CNPJ and the address: who may type them may read them. Others see the last four digits.
    pub async fn see_document(user: &User, firm_id: i64) -> bool {
        Self::create(user, firm_id).await
    }
}

/// Contacts with every typed word in the name, the e-mail or the phone, without regard to case and accents. Never by CPF
/// or CNPJ. The expression is the one of the search index (ADR 0095).
pub fn search_condition(typed: &str) -> db::Condition {
    db::all(words(typed).iter().map(|word| contact_word(word)))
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

#[factory(Contact)]
pub struct ContactFactory;

impl ContactFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Contact> {
        create!(Contact {
            firm_id: 1,
            contact_type: "lead",
            is_company: false,
            status: "new",
            source: "manual",
            name: fake.name(),
            email: Some(fake.unique().email()),
        })
    }
}
