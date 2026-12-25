//! The fixed merge-field catalogue and its server-side resolver (ADR 0066).
//!
//! Resolution is gated by the acting user. A sealed case or a sigiloso case yields no case data at all, and a
//! confidencial case yields data only to the people who may see its confidencial documents. Unresolvable fields
//! are reported as missing, and the user may fill them ad hoc.

use laravel::crypt::Encrypted;
use laravel::db;
use laravel::db::FromRow;

use crate::models::member_oab_registration::OAB_KIND_PRINCIPAL;
use crate::models::{
    CONFIDENTIAL_VIEW_ALL_PERMISSION, CaseMember, Contact, ContactPolicy, FirmUser, LEVEL_CONFIDENCIAL, LEVEL_SIGILOSO,
    LegalCase, MemberOabRegistration, User,
};
use crate::services::document_templates::grammar::Values;
use crate::support::i18n::format_date_br;
use crate::support::money::Money;
use crate::support::practice_areas::practice_area_title;

pub const CLIENT_NAME: &str = "cliente.nome";
pub const CLIENT_DOCUMENT: &str = "cliente.documento";
pub const CLIENT_ADDRESS: &str = "cliente.endereco";
pub const CASE_NUMBER: &str = "processo.numero";
pub const CASE_COURT: &str = "processo.tribunal";
pub const CASE_AREA: &str = "processo.area";
pub const CASE_OPPOSING_PARTY: &str = "processo.parte_contraria";
pub const LAWYER_NAME: &str = "advogado.nome";
pub const LAWYER_OAB: &str = "advogado.oab";
pub const FIRM_NAME: &str = "escritorio.nome";
pub const FIRM_ADDRESS: &str = "escritorio.endereco";
pub const FIRM_OAB: &str = "escritorio.oab";
pub const FIRM_CNPJ: &str = "escritorio.cnpj";
pub const TODAY: &str = "data.hoje";
pub const FEE_CONTRACTED: &str = "honorarios.contratados";

/// Every merge field a template may use: `(name, pt-BR label, source)`.
pub const FIELDS: &[(&str, &str, &str)] = &[
    (CLIENT_NAME, "Nome do cliente", "contato"),
    (
        CLIENT_DOCUMENT,
        "CPF/CNPJ do cliente (mascarado sem permissão)",
        "contato",
    ),
    (
        CLIENT_ADDRESS,
        "Endereço do cliente",
        "não armazenado: preencher manualmente",
    ),
    (CASE_NUMBER, "Número do processo", "processo visível"),
    (CASE_COURT, "Tribunal", "processo visível"),
    (CASE_AREA, "Área de atuação", "processo visível"),
    (CASE_OPPOSING_PARTY, "Parte contrária", "processo visível"),
    (LAWYER_NAME, "Advogado responsável", "processo visível"),
    (LAWYER_OAB, "OAB do advogado responsável", "processo visível"),
    (FIRM_NAME, "Nome do escritório", "escritório"),
    (FIRM_ADDRESS, "Endereço do escritório", "escritório"),
    (FIRM_OAB, "Inscrição do escritório", "escritório"),
    (FIRM_CNPJ, "CNPJ do escritório", "não armazenado: preencher manualmente"),
    (TODAY, "Data de hoje (dd/MM/yyyy)", "data"),
    (FEE_CONTRACTED, "Honorários contratados", "processo visível"),
];

pub fn is_known(name: &str) -> bool {
    FIELDS.iter().any(|(field, _, _)| *field == name)
}

/// Fields that no source stores yet. They are always missing and must be filled in by the user.
pub const MANUAL_ONLY: &[&str] = &[CLIENT_ADDRESS, FIRM_CNPJ];

/// Whether the user may see this case's own data (not just the case row). Sealed and sigiloso cases return
/// nothing, and confidencial cases follow the Vault's confidencial rules.
pub async fn case_data_visible(user: &User, case: &LegalCase) -> laravel::Result<bool> {
    if case.is_sealed {
        return Ok(false);
    }
    match case.effective_confidentiality_level() {
        LEVEL_SIGILOSO => Ok(has(user, case.firm_id, "law.cases.all.view").await
            || has(user, case.firm_id, "law.cases.sealed.manage").await),
        LEVEL_CONFIDENCIAL => Ok(case.responsible_user_id == Some(user.id)
            || CaseMember::is_member(case.id, user.id).await?
            || crate::models::BreakGlassRequest::has_active_grant(case.firm_id, case.id, user.id).await?
            || has(user, case.firm_id, CONFIDENTIAL_VIEW_ALL_PERMISSION).await
            || has(user, case.firm_id, "law.cases.all.view").await),
        _ => Ok(true),
    }
}

async fn has(user: &User, firm_id: i64, permission: &str) -> bool {
    FirmUser::user_has_permission(user.id, firm_id, permission)
        .await
        .unwrap_or(false)
}

/// The resolved values and the context they came from. `values` never holds data the user may not see.
pub struct Resolved {
    pub values: Values,
    pub contact: Option<Contact>,
    pub case: Option<LegalCase>,
}

#[derive(FromRow)]
struct DocumentRow {
    tax_document_encrypted: Option<Encrypted<String>>,
}

#[derive(FromRow)]
struct UserNameRow {
    name: String,
}

/// Resolves merge fields for a subject. Callers have already checked `modelos.usar`. A cross-firm or invisible case
/// or contact returns 404, the same as a missing one.
pub async fn resolve(
    user: &User,
    firm_id: i64,
    legal_case_id: Option<i64>,
    contact_id: Option<i64>,
    can_see_full_document: bool,
) -> laravel::Result<Resolved> {
    let (case, contact) = resolve_subjects(user, firm_id, legal_case_id, contact_id).await?;

    let mut values = Values::new();
    values.insert(TODAY.to_string(), format_date_br(crate::services::retention::today()?));
    insert_firm_values(&mut values, firm_id).await?;
    if let Some(contact) = contact.as_ref().filter(|c| c.anonymized_at.is_none()) {
        insert_contact_values(&mut values, firm_id, contact, can_see_full_document).await?;
    }
    if let Some(case) = &case
        && case_data_visible(user, case).await?
    {
        insert_case_values(&mut values, firm_id, case).await?;
    }

    // Values the user has to supply: never resolved, so never shown as if they came from firm data.
    for field in MANUAL_ONLY {
        values.remove(*field);
    }

    Ok(Resolved { values, contact, case })
}

async fn resolve_subjects(
    user: &User,
    firm_id: i64,
    legal_case_id: Option<i64>,
    contact_id: Option<i64>,
) -> laravel::Result<(Option<LegalCase>, Option<Contact>)> {
    let case = match legal_case_id {
        Some(id) => Some(LegalCase::find_visible(user.id, firm_id, id).await?),
        None => None,
    };
    let contact_id = contact_id.or(case.as_ref().and_then(|c| c.contact_id));
    if let (Some(explicit), Some(case)) = (contact_id, case.as_ref())
        && case.contact_id.is_some_and(|linked| linked != explicit)
    {
        return Err(crate::services::crm_funnel::field_error(
            "contact_id",
            "O contato selecionado não pertence ao processo.",
        ));
    }
    let contact = match contact_id {
        Some(id) => Some(visible_contact(user, firm_id, id).await?),
        None => None,
    };
    Ok((case, contact))
}

async fn visible_contact(user: &User, firm_id: i64, id: i64) -> laravel::Result<Contact> {
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !ContactPolicy::view(user, &contact).await {
        return Err(laravel::abort(404));
    }
    Ok(contact)
}

async fn insert_firm_values(values: &mut Values, firm_id: i64) -> laravel::Result<()> {
    let firm_rows = db::query!("SELECT name, address, oab_registration FROM firms WHERE id = {firm_id}")
        .select_as::<FirmRow>()
        .await?;
    if let Some(firm) = firm_rows.into_iter().next() {
        values.insert(FIRM_NAME.to_string(), firm.name);
        insert_opt(values, FIRM_ADDRESS, firm.address);
        insert_opt(values, FIRM_OAB, firm.oab_registration);
    }
    Ok(())
}

async fn insert_contact_values(
    values: &mut Values,
    firm_id: i64,
    contact: &Contact,
    can_see_full_document: bool,
) -> laravel::Result<()> {
    values.insert(CLIENT_NAME.to_string(), contact.name.clone());
    let contact_row_id = contact.id;
    let docs =
        db::query!("SELECT tax_document_encrypted FROM contacts WHERE firm_id = {firm_id} AND id = {contact_row_id}")
            .select_as::<DocumentRow>()
            .await?;
    if let Some(doc) = docs.into_iter().next().and_then(|row| row.tax_document_encrypted) {
        let shown = if can_see_full_document {
            doc.as_str().to_string()
        } else {
            mask_document(doc.as_str())
        };
        values.insert(CLIENT_DOCUMENT.to_string(), shown);
    }
    Ok(())
}

async fn insert_case_values(values: &mut Values, firm_id: i64, case: &LegalCase) -> laravel::Result<()> {
    insert_opt(values, CASE_NUMBER, case.case_number.clone());
    insert_opt(values, CASE_COURT, case.court.clone());
    let area = case.practice_area.as_deref().and_then(practice_area_title);
    insert_opt(values, CASE_AREA, area.map(str::to_owned));
    insert_opt(values, CASE_OPPOSING_PARTY, case.opposing_party.clone());
    if let Some(cents) = case.contracted_fee_cents {
        values.insert(FEE_CONTRACTED.to_string(), Money::brl(cents).format_pt_br());
    }
    if let Some(lawyer_id) = case.responsible_user_id {
        insert_lawyer_values(values, firm_id, lawyer_id).await?;
    }
    Ok(())
}

async fn insert_lawyer_values(values: &mut Values, firm_id: i64, lawyer_id: i64) -> laravel::Result<()> {
    let names = db::query!("SELECT name FROM users WHERE id = {lawyer_id}")
        .select_as::<UserNameRow>()
        .await?;
    if let Some(row) = names.into_iter().next() {
        values.insert(LAWYER_NAME.to_string(), row.name);
    }
    let registration = MemberOabRegistration::query()
        .filter(
            MemberOabRegistration::firm_id.eq(firm_id)
                & MemberOabRegistration::user_id.eq(lawyer_id)
                & MemberOabRegistration::active.eq(true)
                & MemberOabRegistration::kind.eq(OAB_KIND_PRINCIPAL),
        )
        .first()
        .await?;
    if let Some(registration) = registration {
        values.insert(LAWYER_OAB.to_string(), registration.label());
    }
    Ok(())
}

/// Masks a CPF/CNPJ to its last four digits, the same way the finance views do.
pub fn mask_document(document: &str) -> String {
    let tail: String = document
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("••••{tail}")
}

fn insert_opt(values: &mut Values, field: &str, value: Option<String>) {
    if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
        values.insert(field.to_string(), value);
    }
}

#[derive(FromRow)]
struct FirmRow {
    name: String,
    address: Option<String>,
    oab_registration: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_documents_to_last_four() {
        assert_eq!(mask_document("12345678901"), "••••8901");
    }

    #[test]
    fn catalogue_names_are_unique_and_known() {
        let mut names: Vec<&str> = FIELDS.iter().map(|(name, _, _)| *name).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len());
        assert!(is_known(CLIENT_NAME));
        assert!(!is_known("cliente.senha"));
    }
}
