//! `POST /{Phone number ID}/register` puts a number on the Cloud API and sets, or must match, its two-step PIN
//! (ADR 0057). The PIN is in the body of this one request and nowhere else.
//! <https://developers.facebook.com/documentation/business-messaging/whatsapp/business-phone-numbers/registration>

use serde_json::{Value, json};

use super::check::{CheckFailure, CheckTarget, is_meta_id, refusal};
use super::error::{WhatsappError, WhatsappErrorKind};
use super::transport::{TransportResponse, WhatsappTransport};

/// The six digits. No `Debug`, `Display` or `Serialize` on purpose: nothing can write them by accident.
pub struct Pin(String);

impl Pin {
    pub fn parse(text: &str) -> Option<Self> {
        let six_digits = text.len() == 6 && text.bytes().all(|byte| byte.is_ascii_digit());
        six_digits.then(|| Self(text.to_owned()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitUnit {
    Seconds,
    Minutes,
    Hours,
    Days,
}

/// How long Meta asks to wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wait {
    pub count: u32,
    pub unit: WaitUnit,
}

impl Wait {
    /// Meta documents that `details` says how long, but not in which words. Only a number followed by a unit of time
    /// is taken from it; the text itself is dropped.
    fn from_details(details: &str) -> Option<Self> {
        let words: Vec<&str> = details.split_whitespace().collect();
        words.windows(2).find_map(|pair| {
            let count = pair[0].parse().ok().filter(|count| (1..=999).contains(count))?;
            let unit = match pair[1].trim_end_matches(|c: char| !c.is_alphanumeric()) {
                "second" | "seconds" => WaitUnit::Seconds,
                "minute" | "minutes" => WaitUnit::Minutes,
                "hour" | "hours" => WaitUnit::Hours,
                "day" | "days" => WaitUnit::Days,
                _ => return None,
            };
            Some(Self { count, unit })
        })
    }
}

/// Why a number was not registered. The page has one sentence for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegisterRefusal {
    WrongPin,
    /// Meta uses one code for a wrong PIN and for a restricted account.
    WrongPinOrRestricted,
    PinBlocked(Option<Wait>),
    TooManyRequests,
    NumberNotVerified,
    RecentlyDeleted,
    DeregistrationFailed,
    /// The request may have arrived: nobody knows whether the number is registered now.
    Unconfirmed,
    Other(CheckFailure),
}

impl RegisterRefusal {
    /// The word for the audit entry.
    pub fn code(self) -> &'static str {
        match self {
            Self::WrongPin => "wrong_pin",
            Self::WrongPinOrRestricted => "wrong_pin_or_restricted",
            Self::PinBlocked(_) => "pin_blocked",
            Self::TooManyRequests => "too_many_requests",
            Self::NumberNotVerified => "number_not_verified",
            Self::RecentlyDeleted => "recently_deleted",
            Self::DeregistrationFailed => "deregistration_failed",
            Self::Unconfirmed => "unconfirmed",
            Self::Other(failure) => failure.code(),
        }
    }
}

/// One request, never repeated here: Meta allows 10 for a number in 72 hours.
pub async fn register_at_meta(
    transport: &dyn WhatsappTransport,
    target: &CheckTarget<'_>,
    pin: &Pin,
) -> Result<(), RegisterRefusal> {
    if !is_meta_id(target.phone_number_id) {
        return Err(RegisterRefusal::Other(CheckFailure::WrongId));
    }
    let url = target.url(&format!("{}/register", target.phone_number_id));
    let body = json!({ "messaging_product": "whatsapp", "pin": pin.0 });
    match transport.post_json(&url, target.access_token, &body).await {
        Ok(response) if (200..300).contains(&response.status) => accepted(&response),
        Ok(response) => Err(refused(&response)),
        Err(error) => Err(unanswered(&error)),
    }
}

fn accepted(response: &TransportResponse) -> Result<(), RegisterRefusal> {
    let body: Value = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
    match body["success"].as_bool() {
        Some(true) => Ok(()),
        _ => Err(RegisterRefusal::Unconfirmed),
    }
}

/// The codes of <https://developers.facebook.com/documentation/business-messaging/whatsapp/support/error-codes>.
fn refused(response: &TransportResponse) -> RegisterRefusal {
    let body: Value = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
    let error = &body["error"];
    match error["code"].as_i64() {
        Some(133000) => RegisterRefusal::DeregistrationFailed,
        Some(133005) => RegisterRefusal::WrongPin,
        Some(133006) => RegisterRefusal::NumberNotVerified,
        Some(133008 | 133009) => {
            let details = error["error_data"]["details"].as_str().unwrap_or_default();
            RegisterRefusal::PinBlocked(Wait::from_details(details))
        }
        Some(133015) => RegisterRefusal::RecentlyDeleted,
        Some(133016) => RegisterRefusal::TooManyRequests,
        Some(131031) => RegisterRefusal::WrongPinOrRestricted,
        _ => match refusal(response) {
            CheckFailure::MetaUnavailable => RegisterRefusal::Unconfirmed,
            failure => RegisterRefusal::Other(failure),
        },
    }
}

fn unanswered(error: &WhatsappError) -> RegisterRefusal {
    match error.kind {
        WhatsappErrorKind::Timeout => RegisterRefusal::Unconfirmed,
        WhatsappErrorKind::InvalidToken { .. } => RegisterRefusal::Other(CheckFailure::TokenInvalid),
        _ => RegisterRefusal::Other(CheckFailure::Network),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pin_is_six_digits() {
        assert!(Pin::parse("012345").is_some());
        for wrong in ["", "12345", "1234567", "12345a", "12 456", "１２３４５６", "١٢٣"] {
            assert!(Pin::parse(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn only_a_number_with_a_unit_of_time_is_taken_from_the_details() {
        let wait = |details| Wait::from_details(details).map(|wait| (wait.count, wait.unit));
        assert_eq!(
            wait("Please try again after 30 minutes."),
            Some((30, WaitUnit::Minutes))
        );
        assert_eq!(wait("Try again in 1 hour"), Some((1, WaitUnit::Hours)));
        assert_eq!(wait("PIN 123456 was refused"), None);
        assert_eq!(wait("Wait 100000 seconds"), None);
        assert_eq!(wait(""), None);
    }
}
