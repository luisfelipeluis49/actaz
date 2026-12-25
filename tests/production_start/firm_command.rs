use std::collections::BTreeMap;

use app::mail::MemberInviteMail;
use app::models::activity_log::ActivityLog;
use app::models::profile::{MEMBER_STATUS_ACTIVE, MEMBER_STATUS_INVITED};
use app::models::{Firm, FirmUser, Profile, User};
use laravel::config::mail::MailerConfig;
use laravel::db;
use laravel::mail::{self, Email, SentMessage, Transport};
use laravel::testing::TestCommandResult;
use laravel::testing::prelude::*;

use super::all_rows;
use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

pub(super) const DOMAIN: &str = "silvasouza.example.test";
pub(super) const NEW_ADMIN: &str = "marina@silvasouza.example.test";

/// The options of a good call, with some of them replaced or added.
fn command_line(changes: &[(&str, &str)]) -> Vec<String> {
    let mut options = vec![
        ("--name", "Silva & Souza Advogados"),
        ("--slug", "silva-souza"),
        ("--domain", DOMAIN),
        ("--admin-name", "Marina Souza"),
        ("--admin-email", NEW_ADMIN),
    ];
    for change in changes {
        options.retain(|(option, _)| option != &change.0);
        options.push(*change);
    }
    let words = options.into_iter().flat_map(|(option, value)| [option, value]);
    ["firm:create"]
        .into_iter()
        .chain(words)
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(super) async fn run(app: &Application, changes: &[(&str, &str)]) -> TestCommandResult {
    app.command_args(command_line(changes)).await
}

pub(super) async fn new_firm() -> laravel::Result<Firm> {
    Firm::query().filter(Firm::slug.eq("silva-souza")).first_or_fail().await
}

/// The path of the link, after checking that it leads to the firm's own host.
pub(super) fn path_on_own_host(link: &str) -> String {
    let (origin, token) = link.split_once("/convites/").expect("invitation link");
    let host = origin.split_once("://").expect("address").1;
    assert_eq!(host.split(':').next(), Some(DOMAIN));
    format!("/convites/{}", token.trim())
}

#[laravel::test]
async fn the_administrator_gets_the_invitation_and_works_in_the_new_firm(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let result = run(&app, &[("--domain", " SilvaSouza.example.test")]).await;
    result.assert_successful().assert_output_missing("/convites/");
    result.assert_error_output_missing("/convites/");

    let firm = new_firm().await?;
    assert_eq!(firm.domain.as_deref(), Some(DOMAIN));
    let sent = mail.sent::<MemberInviteMail>();
    assert_eq!(sent.len(), 1);
    let path = path_on_own_host(&sent[0].mailable().accept_url);
    assert_invited_administrator(&firm).await?;

    app.post(path)
        .header("host", DOMAIN)
        .form([
            ("name", "Marina Souza"),
            ("password", "SenhaForte!123"),
            ("password_confirmation", "SenhaForte!123"),
        ])
        .await
        .assert_redirect_to("/erp");
    assert_modules_open(&app).await
}

async fn assert_invited_administrator(firm: &Firm) -> laravel::Result<()> {
    let member = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm.id))
        .first_or_fail()
        .await?;
    let profile = Profile::find_or_fail(member.profile_id).await?;
    assert_eq!(
        (profile.name.as_str(), member.status.as_str()),
        ("Administrator", MEMBER_STATUS_INVITED)
    );
    assert!(!member.active && member.invited_by_user_id.is_none());
    let log = ActivityLog::query()
        .filter(ActivityLog::firm_id.eq(firm.id))
        .get()
        .await?;
    let mut actions: Vec<_> = log.iter().map(|entry| entry.action.as_str()).collect();
    actions.sort_unstable();
    assert_eq!(actions, ["firm.created", "firm_user.invited"]);
    for entry in log {
        assert_eq!(entry.user_id, None, "nobody of ActaZ is signed in on the console");
        assert_eq!(entry.metadata["source"], "console");
    }
    Ok(())
}

async fn assert_modules_open(app: &Application) -> laravel::Result<()> {
    let user = seeded_user(NEW_ADMIN).await?;
    for page in [
        "/erp",
        "/erp/crm/agenda",
        "/erp/juridico/processos",
        "/erp/juridico/prazos",
        "/erp/juridico/processos-parados/regras",
        "/adm/users",
        "/adm/seguranca",
    ] {
        app.get(page).acting_as(&user).await.assert_ok();
    }
    Ok(())
}

/// Nobody of the firm has checked the texts of its website yet, so it goes online only on request (ADR 0091).
#[laravel::test]
async fn the_website_of_a_new_firm_is_off_unless_the_operator_publishes_it(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    run(&app, &[])
        .await
        .assert_successful()
        .assert_error_output_contains("Site público desligado");
    let home = app.get("/").header("host", DOMAIN).await;
    home.assert_redirect_to("/login");
    app.get("/login").header("host", DOMAIN).await.assert_ok();

    let published = [
        ("--slug", "outro"),
        ("--domain", "outro.example.test"),
        ("--admin-email", "outra@example.test"),
        ("--publish-website", ""),
    ];
    run(&app, &published)
        .await
        .assert_successful()
        .assert_error_output_contains("Site público ligado");
    let home = app.get("/").header("host", "outro.example.test").await;
    home.assert_ok()
        .assert_inertia()
        .component("Site/Firm/Home")
        .equals("site.demo", serde_json::Value::Null);
    let firms = Firm::query()
        .filter(Firm::public_site_content.is_not_null())
        .get()
        .await?;
    assert_eq!(firms.len(), 1, "only the demo firm starts with content");
    Ok(())
}

/// Every table that the seeder fills for the demo firm has as many rows for a new firm. A default that is added only
/// to the demo firm later fails here.
#[laravel::test]
async fn a_new_firm_has_all_defaults_of_the_demo_firm(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    run(&app, &[]).await.assert_successful();
    let (demo, new) = (seeded_firm().await?.id, new_firm().await?.id);
    let (demo, new) = (rows_of(demo).await?, rows_of(new).await?);
    let mut filled = 0;
    // The members differ on purpose, and the tax registration of the demo firm for invoices is an example.
    for (table, expected) in demo {
        if expected > 0 && !matches!(table.as_str(), "firm_user" | "firm_nfse_settings") {
            assert_eq!(new[&table], expected, "{table}");
            filled += 1;
        }
    }
    assert!(filled >= 6, "only {filled} tables compared");
    Ok(())
}

/// The number of rows that a firm has in every table of the firms.
async fn rows_of(firm_id: i64) -> laravel::Result<BTreeMap<String, i64>> {
    let rows = db::query!(
        "SELECT table_name::text, (xpath('/row/n/text()', query_to_xml(
             format('SELECT count(*) AS n FROM %I WHERE firm_id = %s', table_name, {firm_id}::bigint),
             false, true, '')))[1]::text::bigint
         FROM information_schema.columns JOIN information_schema.tables USING (table_schema, table_name)
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE' AND column_name = 'firm_id'"
    )
    .select_as::<(String, i64)>()
    .await?;
    Ok(rows.into_iter().collect())
}

#[laravel::test]
async fn the_link_is_printed_only_on_request_and_then_no_mail_leaves(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let result = run(&app, &[("--print-invite-link", "")]).await;
    result.assert_successful();
    mail.assert_nothing_sent();
    let path = path_on_own_host(result.output());
    app.get(path)
        .header("host", DOMAIN)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("valid", true);
    Ok(())
}

#[laravel::test]
async fn a_used_slug_or_domain_changes_nothing(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    run(&app, &[]).await.assert_successful();
    let before = all_rows().await?;
    let other = ("--admin-email", "outra@example.test");
    let slug = run(&app, &[("--domain", "outro.example.test"), other]).await;
    slug.assert_failed()
        .assert_error_output_contains("Já existe um escritório com este slug");
    let domain = run(
        &app,
        &[("--slug", "outro"), ("--domain", "SILVASOUZA.example.test"), other],
    )
    .await;
    domain
        .assert_failed()
        .assert_error_output_contains("Já existe um escritório com este domínio");
    assert_eq!(all_rows().await?, before);
    Ok(())
}

fn with_marketing_site() -> Application {
    app::testing::configure()
        .with_env("ACTAZ_MARKETING_HOST", "actaz.test")
        .create()
}

#[laravel::test(app = with_marketing_site)]
async fn wrong_values_are_named_and_change_nothing(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let before = all_rows().await?;
    for (option, value) in [
        ("--name", " "),
        ("--slug", "silva souza"),
        ("--domain", "https://silvasouza.example.test"),
        ("--domain", "actaz.test"),
        ("--domain", "www.actaz.test"),
        ("--admin-name", " "),
        ("--admin-email", "marina"),
    ] {
        run(&app, &[(option, value)]).await.assert_failed();
    }
    assert_eq!(all_rows().await?, before);
    mail.assert_nothing_sent();
    Ok(())
}

#[laravel::test]
async fn without_the_access_profiles_it_says_what_to_run(app: Application) -> laravel::Result<()> {
    db::query!("DELETE FROM firm_user").delete().await?;
    db::query!("UPDATE profiles SET name = 'Outro' WHERE name = 'Administrator'")
        .update()
        .await?;
    run(&app, &[])
        .await
        .assert_failed()
        .assert_error_output_contains("db:seed --force");
    assert!(new_firm().await.is_err());
    Ok(())
}

/// The rule of the invitations (ADR 0062): the account stays as it is, and its owner accepts with the own password.
#[laravel::test]
async fn an_account_of_another_firm_keeps_its_password(app: Application) -> laravel::Result<()> {
    let before = seeded_user(ADMIN_EMAIL).await?;
    let mail = mail::fake();
    run(&app, &[("--admin-email", ADMIN_EMAIL)]).await.assert_successful();
    let after = seeded_user(ADMIN_EMAIL).await?;
    assert_eq!(
        (&after.name, after.password.as_ref()),
        (&before.name, before.password.as_ref())
    );

    let path = path_on_own_host(&mail.sent::<MemberInviteMail>()[0].mailable().accept_url);
    let accept = |password: &'static str| app.post(&path).form([("current_password", password)]);
    accept("errada").await.assert_invalid(&["current_password"]);
    accept("password").await.assert_redirect_to("/erp");
    let member = FirmUser::active_in_firm(before.id, new_firm().await?.id).await?;
    assert_eq!(member.expect("member").status, MEMBER_STATUS_ACTIVE);
    Ok(())
}

struct BrokenMailer;

impl Transport for BrokenMailer {
    async fn send(&self, _: &Email) -> laravel::Result<SentMessage> {
        Err(std::io::Error::other("the mail server does not answer").into())
    }
}

fn with_broken_mailer() -> Application {
    app::testing::configure()
        .with_config(|config, _| {
            config.mail.add_mailer("broken", MailerConfig::custom("broken"));
            config.mail.default = "broken".to_owned();
        })
        .with_services(|services| {
            services.mail().extend("broken", async |_, _| Ok(BrokenMailer));
        })
        .create()
}

/// Nobody could send the invitation again, so the operator must be able to run the same command a second time.
#[laravel::test(app = with_broken_mailer)]
async fn a_mail_that_fails_leaves_no_firm_behind(app: Application) -> laravel::Result<()> {
    let before = all_rows().await?;
    let result = run(&app, &[]).await;
    result
        .assert_failed()
        .assert_error_output_contains("the mail server does not answer");
    assert_eq!(all_rows().await?, before);
    assert_eq!(User::query().filter(User::email.eq(NEW_ADMIN)).count().await?, 0);
    run(&app, &[("--print-invite-link", "")]).await.assert_successful();
    Ok(())
}
