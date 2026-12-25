//! What leaves the website itself: the instructions of the assistant and the e-mails.

use app::mail::{MemberInviteMail, PortalDocumentRequestMail, PortalLoginCodeMail};
use app::models::firm::WebsiteTransferMechanism;
use app::services::site_assistant::system_prompt;
use laravel::mail::Mailable;
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{DEMO_WORDS, HOST, OWN_WORDS, bare_firm, found, published_firm};
use crate::common::gemini_transport;
use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

#[laravel::test]
async fn the_assistant_knows_only_the_firm_of_its_host(_app: Application) -> laravel::Result<()> {
    let own = system_prompt(&published_firm().await?);
    let demo = system_prompt(&seeded_firm().await?);
    let (own_words, demo_words) = (found(&OWN_WORDS, &own), found(&DEMO_WORDS, &demo));
    assert_eq!((own_words, demo_words), (OWN_WORDS.to_vec(), DEMO_WORDS.to_vec()));
    assert_eq!(found(&DEMO_WORDS, &own), Vec::<&str>::new());
    assert_eq!(found(&OWN_WORDS, &demo), Vec::<&str>::new());
    assert!(own.contains("escritório Moura & Tavares Advocacia"));
    assert!(own.contains("atende por vídeo?"));
    Ok(())
}

#[laravel::test]
async fn the_assistant_is_told_what_the_firm_has_not_published(_app: Application) -> laravel::Result<()> {
    let prompt = system_prompt(&bare_firm().await?);
    assert_eq!(found(&DEMO_WORDS, &prompt), Vec::<&str>::new());
    for line in [
        "Responsável: não informado",
        "ÁREAS DE ATUAÇÃO\nnão informado",
        "ADVOGADOS\nnão informado",
        "- Telefone: não informado",
        "- E-mail: não informado",
        "- Endereço: não informado",
        "- Horário de atendimento: não informado",
        "diga que não tem essa informação",
    ] {
        assert!(prompt.contains(line), "{line}");
    }
    Ok(())
}

fn app_with_gemini() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "test-token")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

/// The request that leaves for the model, not only the function that writes the instructions.
#[laravel::test(app = app_with_gemini)]
async fn a_question_on_the_host_of_a_firm_sends_only_its_data(app: Application) -> laravel::Result<()> {
    let mut firm = published_firm().await?;
    let mut identity = firm.public_site_identity.clone().expect("published");
    identity.website_assistant_enabled = true;
    identity.transfer_basis_confirmed_on = Some("2026-12-05".to_owned());
    identity.transfer_basis_confirmed_by = Some(seeded_user(ADMIN_EMAIL).await?.id);
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some("Estados Unidos".to_owned());
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    let reply = gemini_transport::interaction_reply("interaction-1", "gemini-3.5-flash-lite", "Olá!");
    let transport = gemini_transport::FakeGeminiTransport::install(&app, [gemini_transport::response(200, reply)]);
    app.post("/chatbot/messages")
        .header("host", HOST)
        .json(json!({ "message": "Qual é o telefone?" }))
        .await
        .assert_ok();
    let sent = transport.requests()[0].body.to_string();
    // The redaction of ADR 0075 takes the phone out of it on the way.
    assert!(
        sent.contains("Moura & Tavares") && sent.contains("Rua Jatobá, 4321"),
        "{sent}"
    );
    assert_eq!(found(&DEMO_WORDS, &sent), Vec::<&str>::new());
    Ok(())
}

#[laravel::test]
async fn the_mails_name_only_the_firm_that_sends_them(_app: Application) -> laravel::Result<()> {
    let firm_name = published_firm().await?.name;
    let url = format!("https://{HOST}/");
    let mails = [
        MemberInviteMail {
            firm_name: firm_name.clone(),
            invitee_name: "Ana Lima".to_owned(),
            accept_url: url.clone(),
            ttl_days: 7,
        }
        .build()?,
        PortalLoginCodeMail {
            firm_name: firm_name.clone(),
            contact_name: "Ana Lima".to_owned(),
            magic_url: url.clone(),
            otp_code: "123456".to_owned(),
            ttl_minutes: 15,
        }
        .build()?,
        PortalDocumentRequestMail {
            firm_name,
            contact_name: "Ana Lima".to_owned(),
            portal_url: url,
        }
        .build()?,
    ];
    for mail in mails {
        let mail = format!("{mail:?}");
        assert!(mail.contains("Moura & Tavares Advocacia"), "{mail}");
        assert_eq!(found(&DEMO_WORDS, &mail), Vec::<&str>::new());
    }
    Ok(())
}
