use laravel::config::app::App;
use laravel::db;
use laravel::model::create;
use serde_json::json;

use super::identity::FirmIdentity;
use super::{add_first_stagnation_rule, add_missing_defaults};
use crate::models::{Firm, Profile, record_activity};
use crate::services::user_lifecycle::{InviteParams, IssuedInvite, issue_invite};
use crate::support::validation::field_error;

/// A new firm as the operator typed it.
pub struct FirmRequest<'a> {
    pub name: &'a str,
    pub slug: &'a str,
    pub domain: &'a str,
    pub admin_name: &'a str,
    pub admin_email: &'a str,
    /// Whether the public website is online from the start (ADR 0091).
    pub website_enabled: bool,
}

/// How the first administrator gets the invitation link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InviteDelivery {
    Email,
    /// No e-mail leaves: the caller hands the link over.
    Caller,
}

pub struct CreatedFirm {
    pub firm: Firm,
    pub invite: IssuedInvite,
}

/// Creates a firm with its defaults and invites its first administrator, all in one transaction. The e-mail goes out
/// inside it: nobody could send the invitation again in a firm without members, so a failed e-mail undoes the firm.
pub async fn create_firm(request: &FirmRequest<'_>, delivery: InviteDelivery) -> laravel::Result<CreatedFirm> {
    let identity = FirmIdentity::check(request).await?;
    if delivery == InviteDelivery::Email {
        ensure_mail_leaves()?;
    }
    db::transaction(async |_| {
        let administrator = administrator_profile().await?;
        let firm = insert_firm(&identity, request.website_enabled).await?;
        add_missing_defaults(firm.id).await?;
        add_first_stagnation_rule(firm.id).await?;
        let invite = issue_invite(InviteParams {
            firm: &firm,
            actor_user_id: None,
            name: &identity.admin_name,
            email: &identity.admin_email,
            profile_id: administrator.id,
            supervision_kind: None,
            supervisor_membership_id: None,
            base_origin: &firm_origin(&laravel::config().app, &identity.domain),
        })
        .await?;
        if delivery == InviteDelivery::Email {
            invite.send().await?;
        }
        Ok(CreatedFirm { firm, invite })
    })
    .await
}

/// In production the `log` mailer would write the secret link to the log and deliver nothing.
fn ensure_mail_leaves() -> laravel::Result<()> {
    let config = laravel::config();
    let mailer = config.mail.mailers.get(&config.mail.default);
    if config.app.env.is_production() && mailer.is_none_or(|mailer| mailer.driver() == "log") {
        return Err(field_error(
            "mail",
            "O envio de e-mail não está configurado (MAIL_MAILER). Configure-o ou use --print-invite-link.",
        ));
    }
    Ok(())
}

async fn administrator_profile() -> laravel::Result<Profile> {
    Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .ok_or_else(|| {
            field_error(
                "profile",
                "O perfil Administrador não existe. Rode antes `db:seed --force`.",
            )
        })
}

async fn insert_firm(identity: &FirmIdentity, website_enabled: bool) -> laravel::Result<Firm> {
    if Firm::query().filter(Firm::slug.eq(&identity.slug)).exists().await? {
        return Err(field_error("slug", "Já existe um escritório com este slug."));
    }
    if Firm::query().filter(Firm::domain.eq(&identity.domain)).exists().await? {
        return Err(field_error("domain", "Já existe um escritório com este domínio."));
    }
    let firm = create!(Firm {
        name: &identity.name,
        slug: &identity.slug,
        domain: Some(identity.domain.clone()),
        website_enabled,
    })
    .await?;
    record_activity(
        Some(firm.id),
        None,
        "firm.created",
        Some("Firm"),
        Some(firm.id),
        json!({
            "source": "console",
            "slug": firm.slug,
            "domain": firm.domain,
            "website_enabled": firm.website_enabled,
        }),
    )
    .await?;
    Ok(firm)
}

/// Where the members of the firm reach ActaZ. Outside production, with the scheme and port of `APP_URL`.
fn firm_origin(app: &App, domain: &str) -> String {
    if app.env.is_production() {
        return format!("https://{domain}");
    }
    let (scheme, rest) = app.url.split_once("://").unwrap_or(("http", &app.url));
    let authority = rest.split('/').next().unwrap_or_default();
    let port = authority.rsplit_once(':').map(|(_, port)| format!(":{port}"));
    format!("{scheme}://{domain}{}", port.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use laravel::config::app::Environment;

    use super::*;

    fn origin(env: Environment, url: &str) -> String {
        let app = App {
            env,
            url: url.to_owned(),
            ..App::default()
        };
        firm_origin(&app, "escritorio.com.br")
    }

    #[test]
    fn production_links_use_https_whatever_app_url_says() {
        for url in ["https://erp.actaz.test", "http://localhost:8000"] {
            assert_eq!(origin(Environment::Production, url), "https://escritorio.com.br");
        }
    }

    #[test]
    fn other_environments_keep_the_scheme_and_port_of_app_url() {
        assert_eq!(
            origin(Environment::Local, "http://127.0.0.1:8000"),
            "http://escritorio.com.br:8000"
        );
        assert_eq!(
            origin(Environment::Staging, "https://staging.test/"),
            "https://escritorio.com.br"
        );
    }
}
