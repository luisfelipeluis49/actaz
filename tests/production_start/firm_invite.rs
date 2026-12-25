use app::mail::MemberInviteMail;
use app::models::activity_log::ActivityLog;
use app::models::{FirmUser, User};
use laravel::db;
use laravel::mail::{self, MailFake};
use laravel::testing::TestCommandResult;
use laravel::testing::prelude::*;

use super::all_rows;
use super::firm_command::{DOMAIN, NEW_ADMIN, new_firm, path_on_own_host, run};
use crate::common::members::ADMIN_EMAIL;

const RIGHT_ADDRESS: &str = "marina.souza@silvasouza.example.test";

async fn invite_again(app: &Application, options: &[&str]) -> TestCommandResult {
    let words = ["firm:invite", "--slug", "silva-souza"].iter().chain(options);
    app.command_args(words.map(ToString::to_string).collect::<Vec<_>>())
        .await
}

fn with_address(email: &str) -> [&str; 4] {
    ["--admin-name", "Marina Souza", "--admin-email", email]
}

fn last_path(mail: &MailFake) -> String {
    let sent = mail.sent::<MemberInviteMail>();
    path_on_own_host(&sent.last().expect("invitation").mailable().accept_url)
}

async fn assert_opens(app: &Application, path: &str, valid: bool) {
    let page = app.get(path).header("host", DOMAIN).await;
    page.assert_ok().assert_inertia().equals("valid", valid);
}

async fn accept(app: &Application, path: &str) {
    app.post(path)
        .header("host", DOMAIN)
        .form([
            ("name", "Marina Souza"),
            ("password", "SenhaForte!123"),
            ("password_confirmation", "SenhaForte!123"),
        ])
        .await
        .assert_redirect_to("/erp");
}

async fn console_actions() -> laravel::Result<Vec<String>> {
    let firm_id = new_firm().await?.id;
    let log = ActivityLog::query()
        .filter(ActivityLog::firm_id.eq(firm_id))
        .order_by(ActivityLog::id.asc())
        .get()
        .await?;
    for entry in &log {
        assert_eq!((entry.user_id, &entry.metadata["source"]), (None, &"console".into()));
    }
    Ok(log.into_iter().map(|entry| entry.action).collect())
}

#[laravel::test]
async fn an_expired_invitation_gets_a_new_link_and_the_old_one_stays_dead(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    run(&app, &[]).await.assert_successful();
    let old = last_path(&mail);
    let firm_id = new_firm().await?.id;
    db::query!("UPDATE firm_user SET invite_expires_at = now() - interval '1 day' WHERE firm_id = {firm_id}")
        .update()
        .await?;
    assert_opens(&app, &old, false).await;

    let result = invite_again(&app, &[]).await;
    result.assert_successful().assert_output_missing("/convites/");
    result.assert_error_output_missing("/convites/");

    let sent = mail.sent::<MemberInviteMail>();
    assert_eq!(sent.len(), 2);
    let new = last_path(&mail);
    assert_ne!(new, old);
    assert_opens(&app, &old, false).await;
    assert_eq!(
        console_actions().await?,
        ["firm.created", "firm_user.invited", "firm_user.invite_resent"]
    );
    accept(&app, &new).await;
    Ok(())
}

#[laravel::test]
async fn a_corrected_address_replaces_the_wrong_one(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    run(&app, &[]).await.assert_successful();
    let old = last_path(&mail);
    let result = invite_again(&app, &with_address(" Marina.Souza@silvasouza.example.test")).await;
    result.assert_successful();

    let new = last_path(&mail);
    assert_opens(&app, &old, false).await;
    assert!(User::query().filter(User::email.eq(NEW_ADMIN)).first().await?.is_none());
    let right = User::query()
        .filter(User::email.eq(RIGHT_ADDRESS))
        .first_or_fail()
        .await?;
    assert_eq!(right.name, "Marina Souza");
    assert_eq!(
        console_actions().await?,
        [
            "firm.created",
            "firm_user.invited",
            "firm_user.invite_cancelled",
            "firm_user.invited"
        ]
    );
    accept(&app, &new).await;
    let member = FirmUser::active_in_firm(right.id, new_firm().await?.id).await?;
    assert!(member.is_some_and(|member| member.active));
    Ok(())
}

#[laravel::test]
async fn a_corrected_name_counts_with_the_same_address(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    run(&app, &[("--admin-name", "Mariana Sousa")])
        .await
        .assert_successful();
    let old = last_path(&mail);
    invite_again(&app, &with_address(NEW_ADMIN)).await.assert_successful();
    let invitee = User::query().filter(User::email.eq(NEW_ADMIN)).first_or_fail().await?;
    assert_eq!(invitee.name, "Marina Souza");
    assert_opens(&app, &old, false).await;
    accept(&app, &last_path(&mail)).await;
    Ok(())
}

#[laravel::test]
async fn an_accepted_invitation_ends_the_command(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    run(&app, &[]).await.assert_successful();
    accept(&app, &last_path(&mail)).await;
    let before = all_rows().await?;
    for options in [&[][..], &with_address(RIGHT_ADDRESS), &["--print-invite-link"]] {
        let result = invite_again(&app, options).await;
        result
            .assert_failed()
            .assert_error_output_contains("não espera o primeiro administrador");
    }
    assert_eq!(all_rows().await?, before);
    assert_eq!(mail.sent::<MemberInviteMail>().len(), 1);
    Ok(())
}

/// The members of the demo firm never got an invitation, and somebody works there all the same.
#[laravel::test]
async fn a_firm_with_members_or_an_unknown_one_gets_no_invitation(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let before = all_rows().await?;
    for slug in ["gammaro-goncalves", "nao-existe"] {
        let options = with_address(RIGHT_ADDRESS);
        app.command_args(["firm:invite", "--slug", slug].iter().chain(&options).copied())
            .await
            .assert_failed();
    }
    assert_eq!(all_rows().await?, before);
    mail.assert_nothing_sent();
    Ok(())
}

#[laravel::test]
async fn a_wrong_new_address_leaves_the_invitation_as_it_was(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    run(&app, &[]).await.assert_successful();
    invite_again(&app, &with_address("marina")).await.assert_failed();
    // Without the name, the command cannot know whom it invites.
    invite_again(&app, &["--admin-email", RIGHT_ADDRESS])
        .await
        .assert_failed();
    assert_opens(&app, &last_path(&mail), true).await;
    Ok(())
}

#[laravel::test]
async fn the_link_is_printed_only_on_request(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    run(&app, &[]).await.assert_successful();
    let result = invite_again(
        &app,
        &[&with_address(ADMIN_EMAIL)[..], &["--print-invite-link"]].concat(),
    )
    .await;
    result.assert_successful();
    assert_eq!(mail.sent::<MemberInviteMail>().len(), 1);
    assert_opens(&app, &path_on_own_host(result.output()), true).await;
    Ok(())
}

/// The wrong address belongs to somebody of another firm: the account stays, and nothing of it goes to the right person.
#[laravel::test]
async fn a_stranger_with_the_wrong_address_keeps_account_and_name(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    run(&app, &[("--admin-email", ADMIN_EMAIL)]).await.assert_successful();
    let stranger = User::query()
        .filter(User::email.eq(ADMIN_EMAIL))
        .first_or_fail()
        .await?;
    invite_again(&app, &with_address(RIGHT_ADDRESS))
        .await
        .assert_successful();

    let right = User::query()
        .filter(User::email.eq(RIGHT_ADDRESS))
        .first_or_fail()
        .await?;
    assert_eq!(right.name, "Marina Souza");
    let sent = mail.sent::<MemberInviteMail>();
    assert_eq!(sent.last().expect("invitation").mailable().invitee_name, "Marina Souza");
    let after = User::query()
        .filter(User::email.eq(ADMIN_EMAIL))
        .first_or_fail()
        .await?;
    assert_eq!((after.id, after.name), (stranger.id, stranger.name));
    Ok(())
}
