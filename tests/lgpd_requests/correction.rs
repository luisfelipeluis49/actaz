//! A correction of the data of a client (LGPD Art. 18, III).

use app::services::lgpd_requests;

use super::*;

async fn correct(f: &LgpdFixture, contact: &Contact, name: Option<&str>, email: Option<&str>) -> laravel::Result<()> {
    let request = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "correcao").await?;
    let (id, revision) = (request.id, request.revision);
    lgpd_requests::record_correction(f.firm_a.id, id, f.admin_a.id, revision, name, email, None, "Corrigido").await?;
    Ok(())
}

/// The old address may belong to somebody else, who must not stay in the portal of the client (ADR 0096).
#[laravel::test]
async fn a_corrected_email_ends_the_portal_sessions_of_the_old_one(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let old = "endereco.errado@exemplo.com.br";
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id, name: "Titular da Silva", email: Some(old.to_string()),
    })
    .await?;
    let login = portal_login(&app, &f, &contact, old).await?;

    correct(&f, &contact, Some("Titular de Souza"), Some(old)).await?;
    app.get("/portal").with_cookies_from(&login).await.assert_ok();

    correct(&f, &contact, None, Some("titular@exemplo.com.br")).await?;
    app.get("/portal")
        .with_cookies_from(&login)
        .await
        .assert_redirect_to("/portal/entrar");
    let corrected = Contact::find_or_fail(contact.id).await?;
    assert_eq!(corrected.name, "Titular de Souza");
    assert_eq!(corrected.email.as_deref(), Some("titular@exemplo.com.br"));
    Ok(())
}
