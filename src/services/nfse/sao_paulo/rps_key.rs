//! Identity of one RPS at the city: municipal registration (CCM), series, and number (`tpChaveRPS`).

use crate::services::nfse::provider::NfseTransportError;

const PREFIX: &str = "RPS";
const REGISTRATION_WIDTH: usize = 12;
const SERIES_WIDTH: usize = 5;
const NUMBER_WIDTH: usize = 12;
/// A cancellation signs the CCM in 8 positions (manual, p. 73), so a longer one could issue notes that
/// ActaZ cannot cancel.
pub(super) const MAX_REGISTRATION_DIGITS: usize = 8;

/// The document id stored with each note is this key, so a lookup or a cancellation never depends on
/// settings that changed after the note was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RpsKey {
    registration: u64,
    series: String,
    number: u64,
}

impl RpsKey {
    pub fn new(registration: &str, series: &str, number: i64) -> Result<Self, NfseTransportError> {
        let registration = parse_registration(registration)
            .ok_or_else(|| NfseTransportError::Config("municipal registration (CCM) must have 1 to 8 digits".into()))?;
        let series = series.trim();
        if series.is_empty() || series.len() > SERIES_WIDTH || !series.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(NfseTransportError::Config(
                "RPS series must have 1 to 5 letters or digits".to_owned(),
            ));
        }
        let number = u64::try_from(number)
            .ok()
            .filter(|n| (1..1_000_000_000_000).contains(n))
            .ok_or_else(|| NfseTransportError::Config("RPS number must have 1 to 12 digits".to_owned()))?;
        Ok(Self {
            registration,
            series: series.to_owned(),
            number,
        })
    }

    /// `RPS` + CCM (12) + series (5, padded with `-`) + number (12).
    pub fn document_id(&self) -> String {
        format!(
            "{PREFIX}{:0>REGISTRATION_WIDTH$}{:-<SERIES_WIDTH$}{:0>NUMBER_WIDTH$}",
            self.registration, self.series, self.number
        )
    }

    pub fn from_document_id(id: &str) -> Result<Self, NfseTransportError> {
        Self::split_document_id(id)
            .ok_or_else(|| NfseTransportError::Config("document id is not a São Paulo RPS key".to_owned()))
    }

    fn split_document_id(id: &str) -> Option<Self> {
        let rest = id.strip_prefix(PREFIX).filter(|_| id.is_ascii())?;
        let (registration, rest) = rest.split_at_checked(REGISTRATION_WIDTH)?;
        let (series, number) = rest.split_at_checked(SERIES_WIDTH)?;
        if number.len() != NUMBER_WIDTH || !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Self::new(
            &registration.parse::<u64>().ok()?.to_string(),
            series.trim_end_matches('-'),
            number.parse().ok()?,
        )
        .ok()
    }

    /// Key written in a city reply; `None` when a part is missing or unreadable.
    pub(super) fn from_reply(registration: &str, series: &str, number: &str) -> Option<Self> {
        Self::new(registration, series, number.parse().ok()?).ok()
    }

    pub fn registration(&self) -> u64 {
        self.registration
    }

    pub fn series(&self) -> &str {
        &self.series
    }

    pub fn number(&self) -> u64 {
        self.number
    }
}

/// CCM as a number: 1 to 8 digits, with `.`, `-` and spaces accepted as typed.
pub(super) fn parse_registration(raw: &str) -> Option<u64> {
    let cleaned: String = raw.chars().filter(|c| !matches!(c, '.' | '-' | ' ')).collect();
    let significant = cleaned.trim_start_matches('0');
    if significant.is_empty() || significant.len() > MAX_REGISTRATION_DIGITS {
        return None;
    }
    if !significant.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    significant.parse().ok()
}
