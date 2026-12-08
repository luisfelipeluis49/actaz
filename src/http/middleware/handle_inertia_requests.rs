use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

use serde_json::{Value, json};

use crate::models::{Firm, FirmPolicy, FirmUser, InAppNotification, Profile, User};

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        Box::pin(share_inner(request)).await
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}

async fn share_inner(request: &Request) -> laravel::Result<Props> {
    let raw_user = request
        .user::<User>()
        .await
        .ok()
        .flatten()
        .filter(|u| u.deleted_at.is_none());
    let now = laravel::now();
    let membership = match &raw_user {
        Some(user) => FirmUser::active_for_user(user.id).await?,
        None => None,
    };
    let user = if membership.is_some() { raw_user } else { None };
    let (permissions, can_receive_follow_ups, is_administrator) = match &membership {
        Some(membership) => {
            let profile = Profile::find_or_fail(membership.profile_id).await?;
            (
                membership.permission_keys().await?,
                matches!(profile.name.as_str(), "Administrator" | "AutonomousLawyer")
                    || membership.supervisor_membership_id.is_some(),
                profile.name == "Administrator",
            )
        }
        None => (Vec::new(), false, false),
    };
    let site_identity = match &membership {
        Some(member)
            if request.path() == "/erp"
                || request.path().starts_with("/erp/")
                || request.path().starts_with("/adm/") =>
        {
            site_identity_checklist(member).await?
        }
        _ => Value::Null,
    };
    let supervisor_name = match &membership {
        Some(member) if request.path().starts_with("/erp/crm/") && member.supervisor_membership_id.is_some() => {
            let firm_id = member.firm_id;
            let supervisor_id = member.supervisor_membership_id;
            laravel::db::query!(
                "SELECT users.name FROM firm_user AS supervisor
                    JOIN users ON users.id = supervisor.user_id
                    WHERE supervisor.firm_id = {firm_id} AND supervisor.id = {supervisor_id}"
            )
            .scalar::<String>()
            .await?
        }
        _ => None,
    };
    let notifications = match &membership {
        Some(member)
            if request.path() == "/erp"
                || request.path().starts_with("/erp/")
                || request.path().starts_with("/adm/") =>
        {
            InAppNotification::query()
                .filter(
                    InAppNotification::firm_id.eq(member.firm_id)
                        & InAppNotification::user_id.eq(member.user_id)
                        & InAppNotification::read_at.is_null(),
                )
                .order_by(InAppNotification::id.desc())
                .limit(10)
                .get()
                .await?
        }
        _ => Vec::new(),
    };
    let copyright_year = now.in_tz("America/Sao_Paulo").unwrap_or(now).year();

    Ok(props! {
        siteIdentity => site_identity,
        supervisor_name => supervisor_name,
        notifications => notifications,
        copyrightYear => copyright_year,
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

async fn site_identity_checklist(member: &FirmUser) -> laravel::Result<Value> {
    if !FirmPolicy::site_identity_administrator(member).await? {
        return Ok(Value::Null);
    }
    let firm = Firm::find_or_fail(member.firm_id).await?;
    let missing = firm.public_site_identity.unwrap_or_default().missing();
    Ok(json!({ "missing": missing }))
}
