//! What ActaZ asks Meta after a connection is saved (ADR 0057): two reads and the subscription of the app to the
//! account. The answers of Meta are reduced to a [`CheckFailure`]; its message is never stored or logged.

use laravel::http::client::reqwest::Url;
use serde_json::{Value, json};

use super::error::{WhatsappError, WhatsappErrorKind};
use super::transport::{TransportResponse, WhatsappTransport};

/// The permissions that the token needs: <https://developers.facebook.com/documentation/business-messaging/whatsapp/permissions>
const MANAGEMENT: &str = "whatsapp_business_management";
const MESSAGING: &str = "whatsapp_business_messaging";

/// Why Meta did not accept a connection. The page has one sentence for each [`code`](CheckFailure::code).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckFailure {
    TokenInvalid,
    MissingManagement,
    MissingMessaging,
    NoAccess,
    AppNotAssigned,
    WrongId,
    NumberNotInAccount,
    NumberNotRegistered,
    /// Meta accepted the registration but does not show it yet.
    RegistrationPending,
    NumberUnavailable,
    NumberClaimed,
    AccountRestricted,
    RateLimited,
    MetaUnavailable,
    Network,
    Refused,
}

impl CheckFailure {
    /// The stable word kept in `whatsapp_connections.last_error_code`.
    pub fn code(self) -> &'static str {
        match self {
            Self::TokenInvalid => "token_invalid",
            Self::MissingManagement => "missing_management",
            Self::MissingMessaging => "missing_messaging",
            Self::NoAccess => "no_access",
            Self::AppNotAssigned => "app_not_assigned",
            Self::WrongId => "wrong_id",
            Self::NumberNotInAccount => "number_not_in_account",
            Self::NumberNotRegistered => "number_not_registered",
            Self::RegistrationPending => "registration_pending",
            Self::NumberUnavailable => "number_unavailable",
            Self::NumberClaimed => "number_claimed",
            Self::AccountRestricted => "account_restricted",
            Self::RateLimited => "rate_limited",
            Self::MetaUnavailable => "meta_unavailable",
            Self::Network => "network",
            Self::Refused => "refused",
        }
    }

    /// The same request may pass later: nothing is known to be wrong with the data.
    pub fn is_transient(self) -> bool {
        matches!(self, Self::RateLimited | Self::MetaUnavailable | Self::Network)
    }
}

pub struct CheckTarget<'a> {
    pub graph_base_url: &'a str,
    pub waba_id: &'a str,
    pub phone_number_id: &'a str,
    pub access_token: &'a str,
}

impl CheckTarget<'_> {
    pub(super) fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.graph_base_url.trim_end_matches('/'))
    }
}

/// The number as Meta shows it, for a person to compare with what they meant to connect.
#[derive(Clone, Debug, Default)]
pub struct PhoneNumberSeen {
    pub display_phone_number: Option<String>,
    pub verified_name: Option<String>,
    status: Option<String>,
}

impl PhoneNumberSeen {
    /// Only the states that Meta's documentation makes unusable stop the connection; an unknown one does not.
    /// <https://developers.facebook.com/documentation/business-messaging/whatsapp/business-phone-numbers/phone-numbers>
    fn ensure_ready(&self) -> Result<(), CheckFailure> {
        match self.status.as_deref() {
            Some("PENDING") => Err(CheckFailure::NumberNotRegistered),
            Some("BANNED" | "DELETED" | "DISCONNECTED" | "MIGRATED") => Err(CheckFailure::NumberUnavailable),
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Default)]
pub struct CheckReport {
    /// The Meta app that the token belongs to.
    pub app_name: Option<String>,
    /// Set when the account holds the number, whatever happens afterwards.
    pub number: Option<PhoneNumberSeen>,
    /// `None` when the subscription was not asked for, or its outcome is unknown.
    pub subscribed: Option<bool>,
    pub failure: Option<CheckFailure>,
}

/// Both IDs go into the path of a URL, so anything but digits is refused before a request is built.
pub(super) fn is_meta_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())
}

pub async fn check_at_meta(transport: &dyn WhatsappTransport, target: &CheckTarget<'_>) -> CheckReport {
    let mut report = CheckReport::default();
    if !is_meta_id(target.waba_id) || !is_meta_id(target.phone_number_id) {
        report.failure = Some(CheckFailure::WrongId);
        return report;
    }
    report.failure = run_steps(transport, target, &mut report).await.err();
    report
}

async fn run_steps(
    transport: &dyn WhatsappTransport,
    target: &CheckTarget<'_>,
    report: &mut CheckReport,
) -> Result<(), CheckFailure> {
    let token = read_token_facts(transport, target).await;
    report.app_name.clone_from(&token.app_name);
    token.ensure_usable()?;
    let number = find_number(transport, target).await?;
    let readiness = number.ensure_ready();
    report.number = Some(number);
    subscribe(transport, target, report).await?;
    readiness
}

#[derive(Default)]
struct TokenFacts {
    valid: Option<bool>,
    scopes: Vec<String>,
    app_name: Option<String>,
}

impl TokenFacts {
    fn ensure_usable(&self) -> Result<(), CheckFailure> {
        if self.valid == Some(false) {
            return Err(CheckFailure::TokenInvalid);
        }
        if self.scopes.is_empty() {
            return Ok(());
        }
        let granted = |name: &str| self.scopes.iter().any(|scope| scope == name);
        if !granted(MANAGEMENT) {
            return Err(CheckFailure::MissingManagement);
        }
        if !granted(MESSAGING) {
            return Err(CheckFailure::MissingMessaging);
        }
        Ok(())
    }
}

/// `GET /debug_token`, the only read that names the missing permission. It is advisory: when Meta does not answer it,
/// the calls that follow decide. The token goes in the query, as Meta documents it; no URL is ever logged.
async fn read_token_facts(transport: &dyn WhatsappTransport, target: &CheckTarget<'_>) -> TokenFacts {
    let Ok(mut url) = Url::parse(&target.url("debug_token")) else {
        return TokenFacts::default();
    };
    url.query_pairs_mut().append_pair("input_token", target.access_token);
    let Ok(body) = answer(transport.get_bytes(url.as_str(), target.access_token).await) else {
        return TokenFacts::default();
    };
    let data = &body["data"];
    TokenFacts {
        valid: data["is_valid"].as_bool(),
        scopes: data["scopes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|scope| scope.as_str().map(str::to_string))
            .collect(),
        app_name: text(data, "application"),
    }
}

/// `GET /{WABA ID}/phone_numbers`: proves that the token works, that it reaches the account and that the account holds
/// the number.
/// <https://developers.facebook.com/documentation/business-messaging/whatsapp/reference/whatsapp-business-account/phone-number-management-api>
async fn find_number(
    transport: &dyn WhatsappTransport,
    target: &CheckTarget<'_>,
) -> Result<PhoneNumberSeen, CheckFailure> {
    let path = format!(
        "{}/phone_numbers?fields=id,display_phone_number,verified_name,status&limit=100",
        target.waba_id
    );
    let body = answer(transport.get_bytes(&target.url(&path), target.access_token).await)?;
    let numbers = body["data"].as_array().ok_or(CheckFailure::Refused)?;
    let number = numbers
        .iter()
        .find(|number| number["id"].as_str() == Some(target.phone_number_id))
        .ok_or(CheckFailure::NumberNotInAccount)?;
    let mut seen = PhoneNumberSeen {
        display_phone_number: text(number, "display_phone_number"),
        verified_name: text(number, "verified_name"),
        status: text(number, "status"),
    };
    // `PENDING` alone does not prove that a number is unregistered (Meta's pages also name pending test numbers).
    if seen.status.as_deref() == Some("PENDING") && is_on_cloud_api(transport, target).await {
        seen.status = None;
    }
    Ok(seen)
}

/// Whether Meta hosts the number on the Cloud API. Asked apart, so that a refused field cannot break the first read.
async fn is_on_cloud_api(transport: &dyn WhatsappTransport, target: &CheckTarget<'_>) -> bool {
    let path = format!("{}/phone_numbers?fields=id,host_platform&limit=100", target.waba_id);
    let Ok(body) = answer(transport.get_bytes(&target.url(&path), target.access_token).await) else {
        return false;
    };
    body["data"].as_array().into_iter().flatten().any(|number| {
        number["id"].as_str() == Some(target.phone_number_id) && number["host_platform"].as_str() == Some("CLOUD_API")
    })
}

/// `POST /{WABA ID}/subscribed_apps` with the firm's token subscribes the app of that token to the account.
/// <https://developers.facebook.com/documentation/business-messaging/whatsapp/solution-providers/manage-webhooks>
async fn subscribe(
    transport: &dyn WhatsappTransport,
    target: &CheckTarget<'_>,
    report: &mut CheckReport,
) -> Result<(), CheckFailure> {
    let url = target.url(&format!("{}/subscribed_apps", target.waba_id));
    let outcome =
        answer(transport.post_json(&url, target.access_token, &json!({})).await).and_then(|body| match body["success"]
            .as_bool()
        {
            Some(true) => Ok(()),
            _ => Err(CheckFailure::Refused),
        });
    match outcome {
        Ok(()) => report.subscribed = Some(true),
        Err(failure) if failure.is_transient() => return Err(failure),
        Err(failure) => {
            report.subscribed = Some(false);
            // The account was just read with this token, so what is missing is the right over the app.
            return Err(match failure {
                CheckFailure::NoAccess => CheckFailure::AppNotAssigned,
                other => other,
            });
        }
    }
    Ok(())
}

fn text(value: &Value, key: &str) -> Option<String> {
    let found = value[key].as_str()?.trim();
    (!found.is_empty()).then(|| found.chars().take(64).collect())
}

fn answer(result: Result<TransportResponse, WhatsappError>) -> Result<Value, CheckFailure> {
    match result {
        Ok(response) if (200..300).contains(&response.status) => {
            serde_json::from_slice(&response.body).map_err(|_| CheckFailure::Refused)
        }
        Ok(response) => Err(refusal(&response)),
        Err(error) => Err(match error.kind {
            WhatsappErrorKind::InvalidToken { .. } => CheckFailure::TokenInvalid,
            WhatsappErrorKind::MediaTooLarge => CheckFailure::Refused,
            _ => CheckFailure::Network,
        }),
    }
}

/// Meta's `error.code` decides, because the HTTP status says less.
/// <https://developers.facebook.com/documentation/business-messaging/whatsapp/support/error-codes>
pub(super) fn refusal(response: &TransportResponse) -> CheckFailure {
    let body: Value = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
    match body["error"]["code"].as_i64() {
        Some(0 | 190) => CheckFailure::TokenInvalid,
        Some(3 | 10 | 200..=299 | 131005) => CheckFailure::NoAccess,
        Some(133010) => CheckFailure::NumberNotRegistered,
        Some(33 | 100 | 803) => CheckFailure::WrongId,
        Some(4 | 80007 | 130429) => CheckFailure::RateLimited,
        Some(368 | 131031) => CheckFailure::AccountRestricted,
        Some(1 | 2 | 131000 | 131016 | 133004) => CheckFailure::MetaUnavailable,
        _ => refusal_by_status(response.status),
    }
}

fn refusal_by_status(status: u16) -> CheckFailure {
    match status {
        401 => CheckFailure::TokenInvalid,
        403 => CheckFailure::NoAccess,
        404 => CheckFailure::WrongId,
        429 => CheckFailure::RateLimited,
        500..=599 => CheckFailure::MetaUnavailable,
        _ => CheckFailure::Refused,
    }
}
