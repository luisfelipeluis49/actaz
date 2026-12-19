use app::models::{Contact, contact_consent::ConsentPurpose};
use app::services::contact_intake::current_consent;
use laravel::testing::prelude::*;
use sha2::{Digest, Sha256};

#[laravel::test]
async fn contact_form_records_precontract_basis_and_separate_consent(app: Application) -> laravel::Result<()> {
    app.post("/contato")
        .from("/contato")
        .header("User-Agent", "ActaZ test browser")
        .with_ip(std::net::Ipv4Addr::new(192, 0, 2, 7))
        .form([
            ("first_name", "Joana"),
            ("last_name", "Prado"),
            ("phone", "(11) 91234-5678"),
            ("email", "joana@exemplo.com.br"),
            ("message", "Preciso revisar um contrato."),
            ("service_sensitive_data", "1"),
            ("consent_text_version", "2026-12-04.v1"),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();

    assert_lead_and_consent_rows(&app).await;
    let lead = Contact::query()
        .filter(Contact::email.eq("joana@exemplo.com.br"))
        .first()
        .await?
        .unwrap();
    assert_consent_evidence(&lead).await?;
    assert!(lead.privacy_acknowledged_at.is_some());
    Ok(())
}

/// The lead is stored as a pre-contract lead, with consent for the sensitive-data purpose and none for newsletters.
async fn assert_lead_and_consent_rows(app: &Application) {
    app.assert_database_has(
        "contacts",
        json!({
            "name": "Joana Prado",
            "email": "joana@exemplo.com.br",
            "source": "website_form",
            "contact_type": "lead",
            "legal_basis": "lgpd_7_v",
        }),
    )
    .await;

    // LGPD art. 8º §§1º, 2º and 4º: evidence is specific to each authorized purpose.
    app.assert_database_has(
        "contact_consents",
        json!({
            "purpose": "service_sensitive_data",
            "text_version": "2026-12-04.v1",
            "channel": "website_form",
            "status": "active",
        }),
    )
    .await;
    app.assert_database_missing("contact_consents", json!({ "purpose": "newsletter" }))
        .await;
}

/// The consent evidence stores the hash of the shown text, the IP and the user agent of the submission.
async fn assert_consent_evidence(lead: &Contact) -> laravel::Result<()> {
    let evidence = current_consent(lead.firm_id, lead.id, ConsentPurpose::ServiceSensitiveData)
        .await?
        .unwrap();
    let text: serde_json::Value =
        serde_json::from_str(include_str!("../../resources/consent/2026-12-04.v1.json")).unwrap();
    let expected_hash = hex::encode(Sha256::digest(
        text["service_sensitive_data"].as_str().unwrap().as_bytes(),
    ));
    assert_eq!(evidence.text_hash, expected_hash);
    assert_eq!(evidence.ip_address.as_deref().map(String::as_str), Some("192.0.2.7"));
    assert_eq!(
        evidence.user_agent.as_deref().map(String::as_str),
        Some("ActaZ test browser")
    );
    Ok(())
}

#[laravel::test]
async fn contact_form_requires_privacy_acknowledgment(app: Application) -> laravel::Result<()> {
    app.post("/contato")
        .from("/contato")
        .form([
            ("first_name", "Joana"),
            ("last_name", "Prado"),
            ("phone", "(11) 91234-5678"),
            ("email", "joana@exemplo.com.br"),
        ])
        .await
        .assert_redirect_back_with_errors(&["privacy_acknowledged"]);

    app.assert_database_missing("contacts", json!({ "email": "joana@exemplo.com.br" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn public_intake_rejects_opt_in_under_an_unknown_text_version(app: Application) {
    app.post("/contato")
        .json(json!({
            "first_name": "Joana", "last_name": "Prado", "email": "joana@example.com",
            "phone": "11912345678", "privacy_acknowledged": true,
            "newsletter": true, "consent_text_version": "obsolete",
        }))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[("consent_text_version", "Atualize a página")]);
    app.assert_database_missing("contacts", json!({ "email": "joana@example.com" }))
        .await;
}

#[laravel::test]
async fn public_intake_validates_subject_area(app: Application) {
    for (path, mut data) in [
        ("/contato", json!({"first_name": "Joana", "last_name": "Prado"})),
        (
            "/agendamento",
            json!({"name": "Joana Prado", "area": "direito-do-trabalho",
            "date": "2027-01-15", "time": "10:00"}),
        ),
    ] {
        data["email"] = json!("joana@example.test");
        data["phone"] = json!("11912345678");
        data["privacy_acknowledged"] = json!(true);
        data["practice_area"] = json!("not_a_practice_area");
        app.post(path)
            .json(data)
            .await
            .assert_status(422)
            .assert_invalid_messages(&[("practice_area", "Selecione uma área do assunto válida.")]);
    }
    app.assert_database_missing("contacts", json!({"email": "joana@example.test"}))
        .await;
}

#[laravel::test]
async fn honeypot_submissions_are_discarded(app: Application) -> laravel::Result<()> {
    app.post("/contato")
        .from("/contato")
        .form([
            ("first_name", "Bot"),
            ("last_name", "Spam"),
            ("phone", "000"),
            ("email", "bot@spam.example"),
            ("privacy_acknowledged", "1"),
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
    assert_first_booking_recorded(&app).await;
    assert_second_booking_is_potential_duplicate(&app).await?;
    Ok(())
}

/// A first booking is stored as a contact from the website form.
async fn assert_first_booking_recorded(app: &Application) {
    app.post("/agendamento")
        .from("/agendamento")
        .form([
            ("name", "Carlos Lima"),
            ("email", "carlos@exemplo.com.br"),
            ("phone", "(11) 99999-0000"),
            ("area", "direito-do-trabalho"),
            ("date", "2027-01-15"),
            ("time", "10:00"),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();

    app.assert_database_has(
        "contacts",
        json!({
            "email": "carlos@exemplo.com.br",
            "source": "website_form",
            "legal_basis": "lgpd_7_v",
        }),
    )
    .await;
}

/// The second booking's subject and description are stored encrypted, with the slot and the message. Returns the
/// contact id.
async fn assert_second_booking_text() -> laravel::Result<i64> {
    let (second_id, subject, description) = laravel::db::query!(
        "SELECT c.id, c.subject, c.description FROM contacts c
         JOIN firms f ON f.id = c.firm_id
         WHERE f.slug = 'gammaro-goncalves' AND c.email = 'carlos@exemplo.com.br'
         ORDER BY c.id DESC LIMIT 1"
    )
    .select_one_as::<(i64, String, String)>()
    .await?
    .unwrap();
    let subject = laravel::crypt::decrypt_string(&subject)?;
    let description = laravel::crypt::decrypt_string(&description)?;
    assert!(subject.starts_with("Agendamento: Direito do Trabalho"));
    assert!(subject.ends_with("2027-01-16 às 11:30"));
    assert_eq!(description, "Gostaria de discutir meu contrato.");
    Ok(second_id)
}

/// A second booking by the same person is recorded with its subject, description and a duplicate capture entry.
async fn assert_second_booking_is_potential_duplicate(app: &Application) -> laravel::Result<()> {
    app.post("/agendamento")
        .from("/agendamento")
        .form([
            ("name", "Carlos Lima"),
            ("email", "carlos@exemplo.com.br"),
            ("phone", "(11) 99999-0000"),
            ("area", "direito-do-trabalho"),
            ("date", "2027-01-16"),
            ("time", "11:30"),
            ("message", "Gostaria de discutir meu contrato."),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();
    let second_id = assert_second_booking_text().await?;
    app.assert_database_has(
        "channel_capture_entries",
        json!({
            "contact_id": second_id,
            "channel": "website_form",
            "entry_point": "booking_form",
            "potential_duplicate": true,
        }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn chatbot_lead_is_saved_with_acknowledgment_and_chatbot_source(app: Application) -> laravel::Result<()> {
    app.post("/chatbot/leads")
        .from("/")
        .form([
            ("name", "Marina Alves"),
            ("email", "marina@example.com"),
            ("subject", "Dúvida sobre contrato"),
            ("description", "Gostaria de conversar com a equipe."),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();

    app.assert_database_has(
        "contacts",
        json!({
            "name": "Marina Alves",
            "email": "marina@example.com",
            "legal_basis": "lgpd_7_v",
            "phone": null,
            "source": "website_chatbot",
            "contact_type": "lead",
        }),
    )
    .await;
    let lead = Contact::query()
        .filter(Contact::email.eq("marina@example.com"))
        .first()
        .await?
        .unwrap();
    assert_eq!(
        lead.description.as_deref().map(|text| text.as_str()),
        Some("Gostaria de conversar com a equipe.")
    );
    assert!(lead.privacy_acknowledged_at.is_some());

    Ok(())
}

#[laravel::test]
async fn chatbot_lead_requires_valid_email_and_privacy_acknowledgment(app: Application) -> laravel::Result<()> {
    app.post("/chatbot/leads")
        .from("/")
        .form([
            ("name", "Marina Alves"),
            ("email", "not-an-email"),
            ("subject", "Dúvida"),
            ("description", "Preciso de retorno."),
        ])
        .await
        .assert_redirect_back_with_errors(&["email", "privacy_acknowledged"]);

    app.assert_database_missing("contacts", json!({ "email": "not-an-email" }))
        .await;
    Ok(())
}

#[laravel::test]
async fn website_form_errors_are_in_brazilian_portuguese(app: Application) -> laravel::Result<()> {
    app.post("/contato")
        .json(json!({ "email": "nao-e-email" }))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[
            ("first_name", "Informe seu nome."),
            ("last_name", "Informe seu sobrenome."),
            ("phone", "Informe seu telefone."),
            ("email", "Informe um e-mail válido."),
            ("privacy_acknowledged", "Confirme que leu o aviso de privacidade."),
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
            ("privacy_acknowledged", "Confirme que leu o aviso de privacidade."),
        ]);
    Ok(())
}
