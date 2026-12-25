//! A production server that writes e-mails to its log must not write links there that open an account.

use app::models::{Contact, Firm};
use app::services::portal::{self, Invitation, RequestNotice};
use app::services::user_lifecycle::{InviteParams, invite_member, resend_invite};
use laravel::model::create;
use laravel::testing::prelude::*;

use super::hosts::production_site;
use super::settings::as_production;
use crate::common::members::seeded_firm;

const ORIGIN: &str = "https://um.example.test";

/// The production application has no database, so an answer about e-mail also proves that nothing was stored before.
#[laravel::test]
async fn no_secret_link_is_made_while_mail_goes_to_the_log(_: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let invitation = InviteParams {
        firm: &firm,
        actor_user_id: Some(1),
        name: "Marina Souza",
        email: "marina@example.test",
        profile_id: 1,
        supervision_kind: None,
        supervisor_membership_id: None,
        base_origin: ORIGIN,
    };
    let refused = production_site()
        .scope(async || {
            [
                ("invite", invite_member(invitation).await.err()),
                ("resend", resend_invite(&firm, 1, 1, 1, ORIGIN).await.err()),
                (
                    "portal login",
                    portal::request_login(&firm, "ana@example.test", ORIGIN, None, None)
                        .await
                        .err(),
                ),
            ]
        })
        .await;
    for (what, error) in refused {
        let error = error.expect(what);
        assert_eq!(error.status(), 422, "{what}: {error:?}");
        assert!(format!("{error:?}").contains("e-mails"), "{what}: {error:?}");
    }
    Ok(())
}

async fn invite(firm: &Firm, contact: &Contact) -> laravel::Result<()> {
    let invitation = Invitation {
        actor_user_id: 1,
        ip: None,
        user_agent: None,
        portal_origin: ORIGIN,
    };
    portal::invite_contact(firm, contact, "ana@example.test", invitation).await?;
    Ok(())
}

/// The client gets neither, so staff must not read that they were told. No database here either.
#[laravel::test]
async fn portal_invitations_and_notices_wait_while_mail_goes_to_the_log(_: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let contact = create!(Contact::factory() { firm_id: firm.id, name: "Ana Cliente" }).await?;
    let (invited, notice) = production_site()
        .scope(async || {
            (
                invite(&firm, &contact).await,
                portal::notify_open_requests(&firm, contact.id, ORIGIN).await,
            )
        })
        .await;
    let refused = invited.expect_err("refused");
    assert_eq!(refused.status(), 422);
    assert!(format!("{refused:?}").contains("e-mails"), "{refused:?}");
    assert_eq!(notice?, RequestNotice::None);
    Ok(())
}

/// The same application with sessions that need no database.
fn production_with_sessions() -> Application {
    let settings = [
        ("DURABLE_FILES_ON_LOCAL_DISK", "accepted"),
        ("APP_URL", "https://erp.actaz.test"),
        ("SESSION_DRIVER", "memory"),
    ];
    as_production(app::without_start_checks(), &settings).create()
}

/// The refusal is the same for every address, and nobody waits for an e-mail that only the log gets.
#[laravel::test(app = production_with_sessions)]
async fn no_password_link_is_made_while_mail_goes_to_the_log(app: Application) {
    for email in ["autonomo@gammarogoncalves.com.br", "ninguem@example.test"] {
        app.post("https://erp.actaz.test/esqueci-senha")
            .form([("email", email)])
            .await
            .assert_invalid_messages(&[(
                "email",
                "Este servidor não está configurado para enviar e-mails. Avise o responsável pelo sistema.",
            )]);
    }
}
