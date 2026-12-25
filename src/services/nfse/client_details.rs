//! Client data an authority may ask for beyond name and CPF/CNPJ: address, personal use, and the level of a
//! public-law body (#439, #459, ADR 0086).
//!
//! Kept beside the client's document in `finance_contact_documents`. The address is encrypted as one JSON
//! value; nothing searches it.

use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::validation::InvalidInput;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::record_activity;
use crate::services::client_documents::readable;
use crate::support::municipalities::Municipality;

use super::xml::TakerData;

/// Postal address of a client in Brazil.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientAddress {
    pub street: String,
    pub number: String,
    pub complement: String,
    pub district: String,
    /// IBGE municipality code, 7 digits.
    pub city_ibge: String,
    /// Two-letter state code.
    pub state: String,
    /// CEP, 8 digits.
    pub postal_code: String,
}

/// State codes with the first two digits of their IBGE municipality codes.
const STATES: [(&str, &str); 27] = [
    ("RO", "11"),
    ("AC", "12"),
    ("AM", "13"),
    ("RR", "14"),
    ("PA", "15"),
    ("AP", "16"),
    ("TO", "17"),
    ("MA", "21"),
    ("PI", "22"),
    ("CE", "23"),
    ("RN", "24"),
    ("PB", "25"),
    ("PE", "26"),
    ("AL", "27"),
    ("SE", "28"),
    ("BA", "29"),
    ("MG", "31"),
    ("ES", "32"),
    ("RJ", "33"),
    ("SP", "35"),
    ("PR", "41"),
    ("SC", "42"),
    ("RS", "43"),
    ("MS", "50"),
    ("MT", "51"),
    ("GO", "52"),
    ("DF", "53"),
];

const MAX_FIELD_CHARS: usize = 120;

impl ClientAddress {
    fn is_blank(&self) -> bool {
        *self == Self::default()
    }

    pub fn one_line(&self) -> String {
        let complement = if self.complement.is_empty() {
            String::new()
        } else {
            format!(", {}", self.complement)
        };
        format!(
            "{}, {}{complement}, {}, {} (IBGE {}), CEP {}",
            self.street, self.number, self.district, self.state, self.city_ibge, self.postal_code
        )
    }

    /// For a letter or a contract: with the name of the city, without its code.
    pub fn postal_line(&self) -> String {
        let city = Municipality::find(&self.city_ibge).map_or_else(|| self.state.clone(), |city| city.label());
        let mut parts = vec![self.street.clone(), self.number.clone()];
        parts.extend(Some(self.complement.clone()).filter(|text| !text.is_empty()));
        parts.extend([self.district.clone(), city]);
        let cep = match self.postal_code.len() {
            8 => format!("{}-{}", &self.postal_code[..5], &self.postal_code[5..]),
            _ => self.postal_code.clone(),
        };
        format!("{}, CEP {cep}", parts.join(", "))
    }

    /// Trims and keeps only digits where the field is a number.
    fn trimmed(self) -> Self {
        let digits = |raw: &str| raw.chars().filter(char::is_ascii_digit).collect::<String>();
        Self {
            street: self.street.trim().to_owned(),
            number: self.number.trim().to_owned(),
            complement: self.complement.trim().to_owned(),
            district: self.district.trim().to_owned(),
            city_ibge: digits(&self.city_ibge),
            state: self.state.trim().to_ascii_uppercase(),
            postal_code: digits(&self.postal_code),
        }
    }

    /// Refuses an incomplete address.
    fn normalized(self) -> laravel::Result<Self> {
        let clean = self.trimmed();
        if clean.is_blank() {
            return Ok(clean);
        }
        let problems = clean.problems();
        if problems.is_empty() {
            return Ok(clean);
        }
        let mut errors = InvalidInput::new();
        for (field, message) in problems {
            errors.add(field, message);
        }
        Err(errors.into())
    }

    /// The same check for a form that asks for the city and not for the state: the city says it. A blank address is none.
    pub fn checked(self) -> Result<Option<Self>, Vec<(&'static str, &'static str)>> {
        let mut clean = self.trimmed();
        clean.state = Municipality::find(&clean.city_ibge).map_or_else(String::new, |city| city.state.to_owned());
        if clean.is_blank() {
            return Ok(None);
        }
        let mut problems = clean.problems();
        if clean.state.is_empty() {
            problems.retain(|(field, _)| !matches!(*field, "address_state" | "address_city_ibge"));
            problems.push(("address_city_ibge", "Escolha a cidade na lista."));
        }
        if problems.is_empty() {
            Ok(Some(clean))
        } else {
            Err(problems)
        }
    }

    /// Every field to correct, with its message.
    fn problems(&self) -> Vec<(&'static str, &'static str)> {
        let too_long = |text: &str| text.chars().count() > MAX_FIELD_CHARS;
        let bad_text = |text: &str| text.is_empty() || too_long(text);
        let state = STATES.iter().find(|(state, _)| *state == self.state);
        let city_fits = |prefix: &str| self.city_ibge.len() == 7 && self.city_ibge.starts_with(prefix);
        let checks = [
            (
                self.postal_code.len() != 8,
                "address_postal_code",
                "Informe o CEP com 8 dígitos.",
            ),
            (bad_text(&self.street), "address_street", "Informe o logradouro."),
            (
                bad_text(&self.number),
                "address_number",
                "Informe o número. Se não houver, escreva S/N.",
            ),
            (
                too_long(&self.complement),
                "address_complement",
                "O complemento é longo demais.",
            ),
            (bad_text(&self.district), "address_district", "Informe o bairro."),
            (state.is_none(), "address_state", "Informe a UF com 2 letras (ex.: SP)."),
            (
                state.is_some_and(|(_, prefix)| !city_fits(prefix)),
                "address_city_ibge",
                "Informe o código IBGE do município com 7 dígitos, da mesma UF.",
            ),
        ];
        checks
            .into_iter()
            .filter_map(|(wrong, field, message)| wrong.then_some((field, message)))
            .collect()
    }
}

/// The stored answers; each may be missing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ClientDetails {
    pub address: Option<ClientAddress>,
    pub personal_use: Option<bool>,
    /// `0` not a public-law body, `1` Union, `2` state, `3` Federal District, `4` city (`tpEnteGov`).
    pub public_body_level: Option<String>,
    /// Whether the Union controls this company (level `0`). It withholds as a federal body does (#479).
    pub federal_state_company: Option<bool>,
    /// Whether this state or city (levels `2` to `4`) has the agreement with the Union to withhold CSLL (#479).
    pub csll_agreement: Option<bool>,
}

/// The choice of a form for a company that the Union controls.
const FEDERAL_STATE_COMPANY: &str = "estatal_federal";

impl ClientDetails {
    /// Sets who pays from one choice of a form: a level from `0` to `4`, or `estatal_federal`. Blank is no answer.
    pub fn set_payer(&mut self, choice: Option<&str>, csll_agreement: Option<bool>) -> laravel::Result<()> {
        let Some(choice) = choice.map(str::trim).filter(|choice| !choice.is_empty()) else {
            return Ok(());
        };
        let state_company = choice == FEDERAL_STATE_COMPANY;
        let level = if state_company { "0" } else { choice };
        if !matches!(level, "0" | "1" | "2" | "3" | "4") {
            return Err(invalid(
                "public_body_level",
                "Responda se o cliente é um órgão público e de qual ente.",
            ));
        }
        self.public_body_level = Some(level.to_owned());
        self.federal_state_company = (level == "0").then_some(state_company);
        self.csll_agreement = csll_agreement.filter(|_| matches!(level, "2" | "3" | "4"));
        Ok(())
    }

    fn has_no_answer(&self) -> bool {
        *self == Self::default()
    }
}

/// Stores the details of a client whose CPF/CNPJ is already saved. Blank values keep what is stored, so
/// a form without the address never erases it. The two answers about the payer come with the level: a form that says who
/// pays replaces them, also with no answer.
pub async fn save_client_details(
    firm_id: i64,
    contact_id: i64,
    actor_id: i64,
    details: ClientDetails,
) -> laravel::Result<()> {
    let details = checked_details(details)?;
    if details.has_no_answer() {
        return Ok(());
    }
    db::transaction(async |tx| update_client_details_tx(tx, firm_id, contact_id, &details).await).await?;
    record_client_update(firm_id, contact_id, actor_id, &details).await
}

pub(crate) async fn update_client_details_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    details: &ClientDetails,
) -> laravel::Result<()> {
    let encrypted = match &details.address {
        Some(address) => Some(crypt::encrypt_string(&serde_json::to_string(address)?)?),
        None => None,
    };
    let updated = tx
        .query(
            "UPDATE finance_contact_documents
             SET address_encrypted = COALESCE($3, address_encrypted),
                 personal_use = COALESCE($4, personal_use),
                 federal_state_company = CASE WHEN $5::text IS NULL THEN federal_state_company ELSE $6 END,
                 csll_agreement = CASE WHEN $5::text IS NULL THEN csll_agreement ELSE $7 END,
                 public_body_level = COALESCE($5, public_body_level), updated_at = NOW()
             WHERE firm_id = $1 AND contact_id = $2",
        )
        .bind(firm_id)
        .bind(contact_id)
        .bind(encrypted)
        .bind(details.personal_use)
        .bind(details.public_body_level.as_deref())
        .bind(details.federal_state_company)
        .bind(details.csll_agreement)
        .update()
        .await?;
    if updated == 0 {
        return Err(invalid("document", "Informe primeiro o CPF ou CNPJ do cliente."));
    }
    Ok(())
}

/// Stores the address of a contact that has a document, or removes it.
pub(crate) async fn save_address_tx(
    tx: &mut Transaction<'_>,
    (firm_id, contact_id): (i64, i64),
    address: Option<&ClientAddress>,
) -> laravel::Result<()> {
    let encrypted = match address {
        Some(address) => Some(crypt::encrypt_string(&serde_json::to_string(address)?)?),
        None => None,
    };
    tx.query(
        "UPDATE finance_contact_documents SET address_encrypted = $3, updated_at = clock_timestamp()
         WHERE firm_id = $1 AND contact_id = $2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(encrypted)
    .update()
    .await?;
    Ok(())
}

/// Which answers changed, never the answers themselves.
fn answered(details: &ClientDetails) -> serde_json::Value {
    json!({
        "address": details.address.is_some(),
        "personal_use": details.personal_use.is_some(),
        "public_body_level": details.public_body_level.is_some(),
        "federal_state_company": details.federal_state_company.is_some(),
        "csll_agreement": details.csll_agreement.is_some(),
    })
}

/// Drops an answer about the payer that does not belong to the level it came with.
fn checked_details(details: ClientDetails) -> laravel::Result<ClientDetails> {
    let mut payer = ClientDetails::default();
    payer.set_payer(details.public_body_level.as_deref(), details.csll_agreement)?;
    let company_level = payer.public_body_level.as_deref() == Some("0");
    let address = details
        .address
        .map(ClientAddress::normalized)
        .transpose()?
        .filter(|a| !a.is_blank());
    Ok(ClientDetails {
        address,
        personal_use: details.personal_use,
        federal_state_company: details.federal_state_company.filter(|_| company_level),
        ..payer
    })
}

pub(crate) async fn record_client_update(
    firm_id: i64,
    contact_id: i64,
    actor_id: i64,
    details: &ClientDetails,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.client_details_updated",
        Some("Contact"),
        Some(contact_id),
        answered(details),
    )
    .await?;
    Ok(())
}

/// The stored details for the client's own data export (LGPD).
pub async fn export_client_details(firm_id: i64, contact_id: i64) -> laravel::Result<Option<ClientDetails>> {
    let row = db::query!(
        "SELECT document_kind, document_encrypted, address_encrypted, personal_use, public_body_level,
                federal_state_company, csll_agreement
         FROM finance_contact_documents
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
           AND (address_encrypted IS NOT NULL OR personal_use IS NOT NULL OR public_body_level IS NOT NULL)"
    )
    .select_one_as::<ClientRow>()
    .await?;
    Ok(row.map(ClientRow::into_details))
}

pub async fn client_address(firm_id: i64, contact_id: i64) -> laravel::Result<Option<ClientAddress>> {
    let details = export_client_details(firm_id, contact_id).await?;
    Ok(details.and_then(|details| details.address))
}

/// The client's number and answers as they are stored.
#[derive(db::FromRow)]
pub(super) struct ClientRow {
    pub(super) document_kind: String,
    document_encrypted: String,
    address_encrypted: Option<String>,
    personal_use: Option<bool>,
    public_body_level: Option<String>,
    federal_state_company: Option<bool>,
    csll_agreement: Option<bool>,
}

impl ClientRow {
    /// An unreadable address counts as missing, so the user fills it in again.
    pub(super) fn into_details(self) -> ClientDetails {
        ClientDetails {
            address: self
                .address_encrypted
                .and_then(|raw| serde_json::from_str(&readable(&raw)?).ok()),
            personal_use: self.personal_use,
            public_body_level: self.public_body_level,
            federal_state_company: self.federal_state_company,
            csll_agreement: self.csll_agreement,
        }
    }
}

pub(super) async fn client_row_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<Option<ClientRow>> {
    tx.query(
        "SELECT document_kind, document_encrypted, address_encrypted, personal_use, public_body_level,
                federal_state_company, csll_agreement
         FROM finance_contact_documents WHERE firm_id = $1 AND contact_id = $2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .select_one_as::<ClientRow>()
    .await
}

pub(crate) async fn load_taker_data(
    firm_id: i64,
    contact_id: i64,
    name: &str,
    email: Option<&str>,
) -> laravel::Result<Option<TakerData>> {
    let row = db::query!(
        "SELECT document_kind, document_encrypted, address_encrypted, personal_use, public_body_level,
                federal_state_company, csll_agreement
         FROM finance_contact_documents
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .select_one_as::<ClientRow>()
    .await?;
    Ok(row.and_then(|row| taker_from_row(row, name, email)))
}

/// `None` when the number cannot be read: the note then asks for the CPF or CNPJ, as for a client without one.
pub(super) fn taker_from_row(row: ClientRow, name: &str, email: Option<&str>) -> Option<TakerData> {
    let (document_kind, document_digits) = (row.document_kind.clone(), readable(&row.document_encrypted)?);
    let details = row.into_details();
    Some(TakerData {
        document_kind,
        document_digits,
        name: name.to_owned(),
        email: email.map(str::to_owned),
        address: details.address,
        personal_use: details.personal_use,
        public_body_level: details.public_body_level,
        federal_state_company: details.federal_state_company,
        csll_agreement: details.csll_agreement,
    })
}
