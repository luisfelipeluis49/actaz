use app::models::{Firm, User};
use app::seeders;
use laravel::model::create;
use laravel::testing::prelude::*;

const SETTINGS: &str = "/adm/site-identity";
const HOST: &str = "second.example.test";

async fn second_firm() -> laravel::Result<Firm> {
    create!(Firm::factory() {
        name: "Segundo Escritório",
        domain: Some(HOST.to_owned()),
    })
    .await
}

fn settings() -> serde_json::Value {
    json!({
        "responsible_name": "Sociedade Exemplo",
        "registrations": "sp 001.234\nRJ 5678B",
        "revocation_email": "privacidade@example.test",
        "revocation_phone": "+55 (11) 99987-6543",
    })
}

// CED arts. 39, 44 and 46 and Prov. 205/2021, Anexo Único, “Chatbot”:
// a site may show intake only with public identification and the required assistant notice.
#[laravel::test]
async fn unconfigured_firm_blocks_all_site_intake_before_processing(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = second_firm().await?;
    let http = laravel::http::client::fake().prevent_stray_requests();

    for path in ["/", "/contato", "/agendamento", "/privacidade"] {
        app.get(path)
            .header("Host", HOST)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("publicIdentity", serde_json::Value::Null);
    }

    for (path, payload) in [
        (
            "/contato",
            json!({
                "first_name": "Joana", "last_name": "Silva", "email": "joana@example.test",
                "phone": "11912345678", "privacy_acknowledged": true,
            }),
        ),
        (
            "/agendamento",
            json!({
                "name": "Joana Silva", "email": "joana@example.test", "phone": "11912345678",
                "area": "direito-do-trabalho", "date": "2027-01-15", "time": "10:00",
                "privacy_acknowledged": true,
            }),
        ),
        (
            "/chatbot/leads",
            json!({
                "name": "Joana Silva", "email": "joana@example.test", "subject": "Contato",
                "description": "Gostaria de conversar.", "privacy_acknowledged": true,
            }),
        ),
        ("/chatbot/messages", json!({ "message": "Olá" })),
    ] {
        app.post(path)
            .header("Host", HOST)
            .json(payload)
            .await
            .assert_forbidden();
    }

    http.assert_nothing_sent();
    app.assert_database_missing("contacts", json!({ "firm_id": firm.id }))
        .await;
    app.assert_database_missing("contact_consents", json!({ "firm_id": firm.id }))
        .await;
    Ok(())
}

#[laravel::test]
async fn only_current_firm_administrators_can_view_and_save_identity(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let other = second_firm().await?;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .unwrap();
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();
    let lawyer = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();
    let target = format!("{SETTINGS}/{}", firm.id);

    app.get(SETTINGS).await.assert_redirect();
    app.get(SETTINGS).acting_as(&lawyer).await.assert_forbidden();
    app.patch(&target)
        .acting_as(&lawyer)
        .json(settings())
        .await
        .assert_forbidden();
    app.patch(format!("{SETTINGS}/{}", other.id))
        .acting_as(&admin)
        .json(settings())
        .await
        .assert_status(404);
    app.get("/contato")
        .header("Host", HOST)
        .await
        .assert_inertia()
        .equals("publicIdentity", serde_json::Value::Null);

    app.get(SETTINGS)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Adm/SiteIdentity");
    app.patch(&target)
        .acting_as(&admin)
        .json(settings())
        .await
        .assert_redirect();
    for path in [
        "/",
        "/contato",
        "/agendamento",
        "/atuacao/direito-tributario",
        "/privacidade",
    ] {
        app.get(path)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("publicIdentity.name", "Sociedade Exemplo")
            .equals("publicIdentity.registrations", json!(["OAB/SP 1234", "OAB/RJ 5678B"]));
    }
    app.get("/privacidade")
        .await
        .assert_inertia()
        .equals("controller.email", "privacidade@example.test")
        .equals("controller.phone", "+55 (11) 99987-6543");
    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm.id, "user_id": admin.id, "action": "firm.site_identity_updated",
        }),
    )
    .await;

    app.patch(&target)
        .acting_as(&admin)
        .json(json!({
            "responsible_name": "Sociedade Exemplo", "registrations": "SP 1234",
        }))
        .await
        .assert_redirect();
    app.get("/contato")
        .await
        .assert_inertia()
        .equals("publicIdentity", serde_json::Value::Null);
    app.get("/erp")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("siteIdentity.missing", json!(["revocation_contact"]));
    app.get("/erp")
        .acting_as(&lawyer)
        .await
        .assert_inertia()
        .equals("siteIdentity", serde_json::Value::Null);

    app.patch(&target)
        .acting_as(&admin)
        .json(json!({
            "responsible_name": "Sociedade Exemplo", "registrations": "SP 1234",
            "revocation_phone": "+55 (11) 99987-6543",
        }))
        .await
        .assert_redirect();
    app.get("/contato")
        .await
        .assert_inertia()
        .equals("publicIdentity.name", "Sociedade Exemplo");
    app.post("/contato")
        .from("/contato")
        .form([
            ("first_name", "Joana"),
            ("last_name", "Silva"),
            ("phone", "11912345678"),
            ("email", "joana@example.test"),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();
    app.assert_database_has(
        "contacts",
        json!({
            "firm_id": firm.id, "source": "website_form", "email": "joana@example.test",
        }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn invalid_oab_sections_and_revocation_contacts_are_rejected(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .unwrap();
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();
    let target = format!("{SETTINGS}/{}", firm.id);

    for (field, value) in [
        ("registrations", "XX 1234"),
        ("registrations", "SP 0000"),
        ("revocation_email", "sem-arroba"),
        ("revocation_phone", "+55 (11) 0000-0000"),
    ] {
        let mut payload = settings();
        payload[field] = json!(value);
        app.patch(&target)
            .acting_as(&admin)
            .json(payload)
            .await
            .assert_status(422)
            .assert_invalid(&[field]);
    }
    Ok(())
}
