//! The identity form of `/adm/site-identity/{firm_id}`.

use app::models::Firm;
use serde_json::{Value, json};

/// `form` as a page sends it that was opened just now: with the present revision of the firm at the end of `target`.
pub async fn current_form(target: &str, mut form: Value) -> Value {
    let firm_id: i64 = target
        .rsplit('/')
        .next()
        .and_then(|id| id.parse().ok())
        .expect("a firm id");
    let firm = Firm::find_or_fail(firm_id).await.expect("the firm");
    form["revision"] = json!(firm.public_site_identity.map_or(0, |identity| identity.revision));
    form
}
