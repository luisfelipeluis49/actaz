use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

use serde_json::{Value, json};

use super::active_membership::RESET_PAGE;
use crate::models::filing_proof::MAX_PROOF_KILOBYTES;
use crate::models::{Firm, FirmPolicy, FirmUser, InAppNotification, Profile, User};
use crate::services::security_hardening::note_remember_token;
use crate::services::{certificates, site_theme, vault};
use crate::support::upload_limits;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        Box::pin(share_inner(request)).await
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}

/// The signed-in user and their active membership; a user without one is shown as signed out.
///
/// Every `web` request loads its user here first, which opens a session when it carries only the remember cookie.
async fn signed_in_member(request: &Request) -> laravel::Result<(Option<User>, Option<FirmUser>)> {
    let loaded = request.user::<User>().await.ok().flatten();
    if let (Some(user), Ok(session)) = (&loaded, request.session()) {
        note_remember_token(session, user);
    }
    // A password link may be opened at a browser of somebody else; its page names nobody.
    let raw_user = loaded.filter(|u| u.deleted_at.is_none() && request.path() != RESET_PAGE);
    let membership = match &raw_user {
        Some(user) => FirmUser::active_for_user(user.id).await?,
        None => None,
    };
    let user = if membership.is_some() { raw_user } else { None };
    Ok((user, membership))
}

async fn share_inner(request: &Request) -> laravel::Result<Props> {
    let now = laravel::now();
    let (user, membership) = signed_in_member(request).await?;
    let (permissions, can_receive_follow_ups, is_administrator) = member_access(membership.as_ref()).await?;
    let staff_page =
        request.path() == "/erp" || request.path().starts_with("/erp/") || request.path().starts_with("/adm/");
    let site_identity = match &membership {
        Some(member) if staff_page => site_identity_checklist(member).await?,
        _ => Value::Null,
    };
    let supervisor_name = match &membership {
        Some(member) if request.path().starts_with("/erp/crm/") => supervisor_name(member).await?,
        _ => None,
    };
    let (notifications, unread_notifications_count) = match &membership {
        Some(member) if staff_page => (
            unread_notifications(member).await?,
            unread_notifications_count(member).await?,
        ),
        _ => (Vec::new(), 0),
    };
    let copyright_year = now.in_tz("America/Sao_Paulo").unwrap_or(now).year();

    Ok(props! {
        siteIdentity => site_identity,
        supervisor_name => supervisor_name,
        notifications => notifications,
        unread_notifications_count => unread_notifications_count,
        copyrightYear => copyright_year,
        upload_limits => upload_limits(),
        name => laravel::config().app.name.clone(),
        status => request.session().ok().and_then(|session| session.get::<String>("status")),
        auth => props! {
            user => user,
            permissions => permissions,
            can_receive_follow_ups => can_receive_follow_ups,
            is_administrator => is_administrator,
        },
    })
}

/// The largest file of each kind that the server takes, in bytes, so that the page can say it before an upload.
fn upload_limits() -> Value {
    const KILOBYTE: u64 = 1024;
    json!({
        "document": vault::MAX_DOCUMENT_BYTES,
        "proof": MAX_PROOF_KILOBYTES * KILOBYTE,
        "expense_receipt": upload_limits::EXPENSE_RECEIPT_KILOBYTES * KILOBYTE,
        "invoice_xml": upload_limits::INVOICE_XML_KILOBYTES * KILOBYTE,
        "bank_statement": upload_limits::BANK_STATEMENT_KILOBYTES * KILOBYTE,
        "logo": site_theme::MAX_LOGO_BYTES,
        "favicon": site_theme::MAX_FAVICON_BYTES,
        "certificate": certificates::MAX_PFX_BYTES,
    })
}

/// Permission keys, whether the member receives follow-up reminders, and whether they are an administrator.
async fn member_access(membership: Option<&FirmUser>) -> laravel::Result<(Vec<String>, bool, bool)> {
    let Some(membership) = membership else {
        return Ok((Vec::new(), false, false));
    };
    let profile = Profile::find_or_fail(membership.profile_id).await?;
    Ok((
        membership.permission_keys().await?,
        matches!(profile.name.as_str(), "Administrator" | "AutonomousLawyer")
            || membership.supervisor_membership_id.is_some(),
        profile.name == "Administrator",
    ))
}

/// The supervising lawyer's name, shown to a supervised member in the CRM.
async fn supervisor_name(member: &FirmUser) -> laravel::Result<Option<String>> {
    let Some(supervisor_id) = member.supervisor_membership_id else {
        return Ok(None);
    };
    let firm_id = member.firm_id;
    laravel::db::query!(
        "SELECT users.name FROM firm_user AS supervisor
            JOIN users ON users.id = supervisor.user_id
            WHERE supervisor.firm_id = {firm_id} AND supervisor.id = {supervisor_id}"
    )
    .scalar::<String>()
    .await
}

async fn unread_notifications(member: &FirmUser) -> laravel::Result<Vec<InAppNotification>> {
    InAppNotification::query()
        .filter(InAppNotification::visible_to(member.user_id, member.firm_id) & InAppNotification::read_at.is_null())
        .order_by(InAppNotification::id.desc())
        .limit(10)
        .get()
        .await
}

async fn unread_notifications_count(member: &FirmUser) -> laravel::Result<i64> {
    let count = InAppNotification::query()
        .filter(InAppNotification::visible_to(member.user_id, member.firm_id) & InAppNotification::read_at.is_null())
        .count()
        .await?;
    Ok(count as i64)
}

async fn site_identity_checklist(member: &FirmUser) -> laravel::Result<Value> {
    if !FirmPolicy::site_identity_administrator(member).await? {
        return Ok(Value::Null);
    }
    let firm = Firm::find_or_fail(member.firm_id).await?;
    let missing = firm.public_site_identity.unwrap_or_default().missing();
    Ok(json!({ "missing": missing, "website_enabled": firm.website_enabled }))
}
