//! Client address in the limits of the city's schema (`tpEndereco`).

use crate::services::nfse::client_details::ClientAddress;

use super::text::to_city_text;

const MAX_STREET: usize = 50;
const MAX_NUMBER: usize = 10;
const MAX_COMPLEMENT: usize = 30;
const MAX_DISTRICT: usize = 30;

/// Address ready to send. Fields that do not fit are refused, never cut.
pub(super) struct CityAddress {
    pub street: String,
    pub number: String,
    pub complement: String,
    pub district: String,
    pub city_ibge: String,
    pub state: String,
    pub postal_code: String,
}

impl CityAddress {
    /// Returns the pt-BR reason when a field cannot be sent.
    pub(super) fn from_client(address: &ClientAddress) -> Result<Self, String> {
        Ok(Self {
            street: fitted("logradouro", &address.street, MAX_STREET, true)?,
            number: fitted("número", &address.number, MAX_NUMBER, true)?,
            complement: fitted("complemento", &address.complement, MAX_COMPLEMENT, false)?,
            district: fitted("bairro", &address.district, MAX_DISTRICT, true)?,
            city_ibge: address.city_ibge.clone(),
            state: address.state.clone(),
            postal_code: address.postal_code.clone(),
        })
    }
}

fn fitted(label: &str, raw: &str, max: usize, required: bool) -> Result<String, String> {
    let city = to_city_text(raw);
    if required && city.text.is_empty() {
        return Err(format!("Informe o {label} do endereço do cliente."));
    }
    if !city.unsupported.is_empty() {
        return Err(format!(
            "O {label} do endereço do cliente tem caracteres que a prefeitura não aceita."
        ));
    }
    if city.text.chars().count() > max {
        return Err(format!(
            "O {label} do endereço do cliente passa do limite de {max} caracteres da prefeitura; abrevie."
        ));
    }
    Ok(city.text)
}
