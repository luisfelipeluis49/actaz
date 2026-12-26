//! Revealing a court credential (#28). The only place a credential's login and password leave the server.
//!
//! `laravel-rust` 0.1.4 has no "recently confirmed password" middleware, so every reveal asks for the user's
//! current password (`current_password` rule). Each reveal is logged with the credential id only.

use laravel::auth::Authenticated;
use laravel::hash::Password;
use laravel::prelude::*;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::court_credential::{CourtCredential, CourtCredentialPolicy};
use crate::models::{User, record_activity};
use crate::support::lenient_encrypted::LenientEncrypted;

#[laravel::input]
#[validate(authenticated)]
pub struct RevealInput {
    #[validate(
        required.message("Informe sua senha para revelar a credencial."),
        current_password.message("Senha incorreta.")
    )]
    pub password: Password,
}

/// Returns the plaintext as JSON (`Cache-Control: no-store`), never through Inertia props or the session.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(credential_id): Params<i64>,
    Valid(_input): Valid<RevealInput>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let credential = CourtCredential::find_visible(user.id, ctx.firm.id, credential_id).await?;
    user.authorize(CourtCredentialPolicy::reveal, &credential).await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "court_credential.revealed",
        Some("CourtCredential"),
        Some(credential.id),
        json!({ "legal_case_id": credential.legal_case_id }),
    )
    .await?;

    // Never the words of the fault: somebody would type them into the portal of the court.
    let open = |text: &LenientEncrypted<String>| text.read("court_credentials", credential.id).ok().flatten().cloned();
    let body = json!({
        "login": open(&credential.login),
        "password": open(&credential.password),
        "notes": open(&credential.notes),
        "notes_unreadable": credential.notes.is_unreadable(),
    });

    Ok(Json(body).with_headers([("cache-control", "no-store"), ("pragma", "no-cache")]))
}
