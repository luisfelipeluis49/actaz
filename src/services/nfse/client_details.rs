//! Client data an authority may ask for beyond name and CPF/CNPJ: address, personal use, and the level of a
//! public-law body (#439, #459, ADR 0086).
//!
//! Kept beside the client's document in `finance_contact_documents`. The address is encrypted as one JSON
//! value; nothing searches it.

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::record_activity;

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

    /// Trims, keeps only digits where the field is a number, and refuses an incomplete address.
    fn normalized(self) -> laravel::Result<Self> {
        let digits = |raw: &str| raw.chars().filter(char::is_ascii_digit).collect::<String>();
        let clean = Self {
            street: self.street.trim().to_owned(),
            number: self.number.trim().to_owned(),
            complement: self.complement.trim().to_owned(),
            district: self.district.trim().to_owned(),
            city_ibge: digits(&self.city_ibge),
            state: self.state.trim().to_ascii_uppercase(),
            postal_code: digits(&self.postal_code),
        };
        if clean.is_blank() {
            return Ok(clean);
        }
        clean.ensure_complete()?;
        Ok(clean)
    }

    fn ensure_complete(&self) -> laravel::Result<()> {
        let texts = [
            ("address_street", &self.street, "Informe o logradouro."),
            (
                "address_number",
                &self.number,
                "Informe o número. Se não houver, escreva S/N.",
            ),
            ("address_district", &self.district, "Informe o bairro."),
        ];
        for (field, value, message) in texts {
            if value.is_empty() || value.chars().count() > MAX_FIELD_CHARS {
                return Err(invalid(field, message));
            }
        }
        if self.complement.chars().count() > MAX_FIELD_CHARS {
            return Err(invalid("address_complement", "O complemento é longo demais."));
        }
        if self.postal_code.len() != 8 {
            return Err(invalid("address_postal_code", "Informe o CEP com 8 dígitos."));
        }
        let Some((_, prefix)) = STATES.iter().find(|(state, _)| *state == self.state) else {
            return Err(invalid("address_state", "Informe a UF com 2 letras (ex.: SP)."));
        };
        if self.city_ibge.len() != 7 || !self.city_ibge.starts_with(prefix) {
            return Err(invalid(
                "address_city_ibge",
                "Informe o código IBGE do município com 7 dígitos, da mesma UF.",
            ));
        }
        Ok(())
    }
}

/// The stored answers; each may be missing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ClientDetails {
    pub address: Option<ClientAddress>,
    pub personal_use: Option<bool>,
    /// `0` not a public-law body, `1` Union, `2` state, `3` Federal District, `4` city (`tpEnteGov`).
    pub public_body_level: Option<String>,
}

impl ClientDetails {
    /// Reads the stored columns. An unreadable address counts as missing, so the user fills it in again.
    pub(super) fn from_columns(
        address: Option<Encrypted<String>>,
        personal_use: Option<bool>,
        public_body_level: Option<String>,
    ) -> Self {
        Self {
            address: address.and_then(|raw| serde_json::from_str(raw.as_str()).ok()),
            personal_use,
            public_body_level,
        }
    }
}

/// Stores the details of a client whose CPF/CNPJ is already saved. Blank values keep what is stored, so
/// a form without the address never erases it.
pub async fn save_client_details(
    firm_id: i64,
    contact_id: i64,
    actor_id: i64,
    details: ClientDetails,
) -> laravel::Result<()> {
    let ClientDetails {
        address,
        personal_use,
        public_body_level,
    } = checked_details(details)?;
    if address.is_none() && personal_use.is_none() && public_body_level.is_none() {
        return Ok(());
    }
    let encrypted = match &address {
        Some(address) => Some(crypt::encrypt_string(&serde_json::to_string(address)?)?),
        None => None,
    };
    let updated = db::query!(
        "UPDATE finance_contact_documents
         SET address_encrypted = COALESCE({encrypted}, address_encrypted),
             personal_use = COALESCE({personal_use}, personal_use),
             public_body_level = COALESCE({public_body_level}, public_body_level), updated_at = NOW()
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(invalid("document", "Informe primeiro o CPF ou CNPJ do cliente."));
    }
    // Which answers changed, never the answers themselves.
    let answered = json!({
        "address": address.is_some(),
        "personal_use": personal_use.is_some(),
        "public_body_level": public_body_level.is_some(),
    });
    record_client_update(firm_id, contact_id, actor_id, answered).await
}

fn checked_details(details: ClientDetails) -> laravel::Result<ClientDetails> {
    if details
        .public_body_level
        .as_deref()
        .is_some_and(|level| !matches!(level, "0" | "1" | "2" | "3" | "4"))
    {
        return Err(invalid(
            "public_body_level",
            "Responda se o cliente é um órgão público e de qual ente.",
        ));
    }
    let address = details
        .address
        .map(ClientAddress::normalized)
        .transpose()?
        .filter(|a| !a.is_blank());
    Ok(ClientDetails { address, ..details })
}

async fn record_client_update(
    firm_id: i64,
    contact_id: i64,
    actor_id: i64,
    answered: serde_json::Value,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.client_details_updated",
        Some("Contact"),
        Some(contact_id),
        answered,
    )
    .await?;
    Ok(())
}

/// The stored details for the client's own data export (LGPD).
pub async fn export_client_details(firm_id: i64, contact_id: i64) -> laravel::Result<Option<ClientDetails>> {
    let row = db::query!(
        "SELECT address_encrypted, personal_use, public_body_level FROM finance_contact_documents
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
           AND (address_encrypted IS NOT NULL OR personal_use IS NOT NULL OR public_body_level IS NOT NULL)"
    )
    .select_one_as::<(Option<Encrypted<String>>, Option<bool>, Option<String>)>()
    .await?;
    Ok(row.map(|(address, personal_use, level)| ClientDetails::from_columns(address, personal_use, level)))
}

/// Row used to rebuild the client inside a transaction.
pub(super) type ClientRow = (
    String,
    Encrypted<String>,
    Option<Encrypted<String>>,
    Option<bool>,
    Option<String>,
);

pub(super) async fn client_row_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<Option<ClientRow>> {
    tx.query(
        "SELECT document_kind, document_encrypted, address_encrypted, personal_use, public_body_level
         FROM finance_contact_documents WHERE firm_id = $1 AND contact_id = $2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .select_one_as::<ClientRow>()
    .await
}
