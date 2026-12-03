use app::seeders;
use laravel::testing::prelude::*;

const PAGES: &[(&str, &str)] = &[
    ("/", "Site/Home"),
    ("/escritorio", "Site/Office"),
    ("/atuacao", "Site/PracticeAreas"),
    ("/atuacao/direito-tributario", "Site/PracticeArea"),
    ("/agendamento", "Site/Booking"),
    ("/clientes", "Site/Clients"),
    ("/contato", "Site/Contact"),
    ("/privacidade", "Site/Privacy"),
];

#[laravel::test]
async fn every_public_page_renders(app: Application) {
    for (path, component) in PAGES {
        app.get(path).await.assert_ok().assert_inertia().component(component);
    }
}

#[laravel::test]
async fn unknown_practice_area_is_not_found(app: Application) {
    app.get("/atuacao/direito-espacial").await.assert_status(404);
}

#[laravel::test]
async fn contact_form_creates_a_website_lead_with_consent(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;

    app.post("/contato")
        .from("/contato")
        .form([
            ("first_name", "Joana"),
            ("last_name", "Prado"),
            ("phone", "(11) 91234-5678"),
            ("email", "joana@exemplo.com.br"),
            ("message", "Preciso revisar um contrato."),
            ("lgpd_consent", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();

    app.assert_database_has(
        "contacts",
        json!({
            "name": "Joana Prado",
            "email": "joana@exemplo.com.br",
            "source": "website_form",
            "contact_type": "lead",
        }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn contact_form_requires_lgpd_consent(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;

    app.post("/contato")
        .from("/contato")
        .form([
            ("first_name", "Joana"),
            ("last_name", "Prado"),
            ("phone", "(11) 91234-5678"),
            ("email", "joana@exemplo.com.br"),
        ])
        .await
        .assert_redirect_back_with_errors(&["lgpd_consent"]);

    app.assert_database_missing("contacts", json!({ "email": "joana@exemplo.com.br" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn honeypot_submissions_are_discarded(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;

    app.post("/contato")
        .from("/contato")
        .form([
            ("first_name", "Bot"),
            ("last_name", "Spam"),
            ("phone", "000"),
            ("email", "bot@spam.example"),
            ("lgpd_consent", "1"),
            ("website", "https://spam.example"),
        ])
        .await
        .assert_redirect_back_without_errors();

    app.assert_database_missing("contacts", json!({ "email": "bot@spam.example" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn booking_form_records_area_date_and_time(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;

    app.post("/agendamento")
        .from("/agendamento")
        .form([
            ("name", "Carlos Lima"),
            ("email", "carlos@exemplo.com.br"),
            ("phone", "(11) 99999-0000"),
            ("area", "direito-do-trabalho"),
            ("date", "2027-01-15"),
            ("time", "10:00"),
            ("lgpd_consent", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();

    app.assert_database_has(
        "contacts",
        json!({
            "email": "carlos@exemplo.com.br",
            "source": "website_form",
            "subject": "Agendamento: Direito do Trabalho em 2027-01-15 às 10:00",
        }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn chatbot_lead_is_saved_with_consent_and_chatbot_source(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;

    app.post("/chatbot/leads")
        .from("/")
        .form([
            ("name", "Marina Alves"),
            ("email", "marina@example.com"),
            ("subject", "Dúvida sobre contrato"),
            ("description", "Gostaria de conversar com a equipe."),
            ("lgpd_consent", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();

    app.assert_database_has(
        "contacts",
        json!({
            "name": "Marina Alves",
            "email": "marina@example.com",
            "subject": "Dúvida sobre contrato",
            "description": "Gostaria de conversar com a equipe.",
            "phone": null,
            "source": "website_chatbot",
            "contact_type": "lead",
        }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn chatbot_lead_requires_valid_email_and_consent(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;

    app.post("/chatbot/leads")
        .from("/")
        .form([
            ("name", "Marina Alves"),
            ("email", "not-an-email"),
            ("subject", "Dúvida"),
            ("description", "Preciso de retorno."),
        ])
        .await
        .assert_redirect_back_with_errors(&["email", "lgpd_consent"]);

    app.assert_database_missing("contacts", json!({ "email": "not-an-email" }))
        .await;
    Ok(())
}

#[laravel::test]
async fn chatbot_faq_uses_the_host_resolved_firm(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;

    let response = app.get("/chatbot/faq").await;
    response.assert_ok();
    let faq = response.json();
    assert!(faq.as_array().is_some_and(|items| !items.is_empty()));
    assert!(faq[0]["question"].as_str().is_some());
    assert!(faq[0]["answer"].as_str().is_some());
    Ok(())
}

#[laravel::test]
async fn website_form_errors_are_in_brazilian_portuguese(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;

    app.post("/contato")
        .json(json!({ "email": "nao-e-email" }))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[
            ("first_name", "Informe seu nome."),
            ("last_name", "Informe seu sobrenome."),
            ("phone", "Informe seu telefone."),
            ("email", "Informe um e-mail válido."),
            ("lgpd_consent", "Para enviar, autorize o uso dos seus dados"),
        ]);

    app.post("/agendamento")
        .json(json!({ "date": "amanhã" }))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[
            ("name", "Informe seu nome."),
            ("email", "Informe seu e-mail."),
            ("area", "Escolha a área de atuação."),
            ("date", "Informe uma data válida."),
            ("time", "Escolha o horário."),
        ]);

    app.post("/chatbot/leads")
        .json(json!({ "email": "nao-e-email" }))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[
            ("name", "Informe seu nome."),
            ("email", "Informe um e-mail válido."),
            ("subject", "Informe o assunto."),
            ("description", "Descreva sua solicitação."),
            ("lgpd_consent", "Para enviar, autorize o uso dos seus dados"),
        ]);
    Ok(())
}
