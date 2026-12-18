use app::models::Firm;
use app::models::firm::PublicSiteIdentity;
use laravel::model::create;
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
async fn privacy_page_uses_the_resolved_firms_revocation_channel(app: Application) -> laravel::Result<()> {
    create!(Firm::factory() {
        name: "Segundo Escritório",
        domain: Some("outro.example.test".to_owned()),
        phone: Some("+55 11 98989-8989".to_owned()),
        public_site_identity: Some(PublicSiteIdentity {
            revocation_phone: Some("+55 11 99987-6543".to_owned()),
            ..PublicSiteIdentity::default()
        }),
    })
    .await?;

    app.get("/privacidade")
        .header("Host", "outro.example.test")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Site/Privacy")
        .equals("controller.name", "Segundo Escritório")
        .equals("controller.email", serde_json::Value::Null)
        .equals("controller.phone", "+5511999876543");
    Ok(())
}

#[laravel::test]
async fn unknown_practice_area_is_not_found(app: Application) {
    app.get("/atuacao/direito-espacial").await.assert_status(404);
}
