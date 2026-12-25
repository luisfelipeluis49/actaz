use app::mail::MemberInviteMail;
use laravel::mail;
use laravel::model::update;
use laravel::testing::prelude::*;

use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

fn with_an_https_address() -> Application {
    app::testing::configure()
        .with_env("APP_URL", "https://erp.actaz.test:8443")
        .create()
}

/// The request comes over plain HTTP with a port of the sender's choice, as behind a proxy that is not listed.
#[laravel::test(app = with_an_https_address)]
async fn an_invitation_leads_to_the_domain_of_the_firm(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let mut firm = seeded_firm().await?;
    update!(firm {
        domain: Some("silvasouza.example.test".to_owned())
    })
    .await?;
    let profile = firm_profile(&firm).await?;
    app.post("http://erp.actaz.test:9999/adm/users/convites")
        .acting_as(&admin)
        .form([
            ("name", "Dra. Helena"),
            ("email", "helena@example.test"),
            ("profile_id", &profile),
        ])
        .await
        .assert_redirect();
    let link = mail.sent::<MemberInviteMail>()[0].mailable().accept_url.clone();
    assert!(
        link.starts_with("https://silvasouza.example.test:8443/convites/"),
        "{link}"
    );
    Ok(())
}

async fn firm_profile(firm: &app::models::Firm) -> laravel::Result<String> {
    let member = app::models::FirmUser::query()
        .filter(app::models::FirmUser::firm_id.eq(firm.id))
        .first_or_fail()
        .await?;
    Ok(member.profile_id.to_string())
}
