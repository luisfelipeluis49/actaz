//! The website in the administration page: who may change it, and what is checked.

use app::models::{ActivityLog, Firm, PublicSiteContent};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::{get, published_firm};
use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

fn form() -> Value {
    json!({
        "revision": 0,
        "phone": "(11) 3456-7890",
        "email": "contato@example.test",
        "address": "  Rua Nova, 10 \n São Paulo/SP ",
        "office_hours": "",
        "practice_areas": ["direito-do-trabalho", "direito-empresarial"],
        "lawyers": "sp 012.345 Ana  Lima\n\nRJ 678B João da Silva\nSP 12345 Ana Lima",
    })
}

#[laravel::test]
async fn an_administrator_saves_the_content_and_the_demo_look_stays(app: Application) -> laravel::Result<()> {
    let (firm, admin) = (seeded_firm().await?, seeded_user(ADMIN_EMAIL).await?);
    let look = firm.public_site_content.clone().expect("seeded").demo;
    app.put(format!("/adm/site-identity/{}/website", firm.id))
        .acting_as(&admin)
        .json(form())
        .await
        .assert_redirect_to("/adm/site-identity");

    let saved = Firm::find_or_fail(firm.id).await?;
    let content = saved.public_site_content.expect("saved");
    assert_eq!(content.phone.as_deref(), Some("+551134567890"));
    assert_eq!(content.address.as_deref(), Some("Rua Nova, 10 São Paulo/SP"));
    assert_eq!(content.office_hours, None);
    assert_eq!(content.practice_areas, ["direito-empresarial", "direito-do-trabalho"]);
    let lawyers: Vec<_> = content
        .lawyers
        .iter()
        .map(|lawyer| format!("{} {} {}", lawyer.state, lawyer.number, lawyer.name))
        .collect();
    assert_eq!(lawyers, ["SP 12345 Ana Lima", "RJ 678B João da Silva"]);
    assert!(look.is_some() && content.demo == look && saved.website_enabled);

    let page = app.get("/adm/site-identity").acting_as(&admin).await;
    page.assert_ok()
        .assert_inertia()
        .equals("website.revision", 1)
        .equals("website.phone", "(11) 3456-7890")
        .equals("website.enabled", true)
        .equals("website.lawyers.0.name", "Ana Lima");
    assert!(
        !page.text().contains("legal_name"),
        "the look of the demo firm is not a setting"
    );
    Ok(())
}

/// The form starts with the phone and address of the firm's record, and says that nobody has saved them. An empty field
/// that was saved stays empty.
#[laravel::test]
async fn the_form_suggests_the_contact_of_the_record_once(app: Application) -> laravel::Result<()> {
    let (mut firm, admin) = (seeded_firm().await?, seeded_user(ADMIN_EMAIL).await?);
    for (address, content, suggested) in [
        (
            "Rua Ipiranga, 77, São Paulo/SP",
            None,
            json!("Rua Ipiranga, 77, São Paulo/SP"),
        ),
        ("Endereço 1 a confirmar", None, Value::Null),
        (
            "Rua Ipiranga, 77, São Paulo/SP",
            Some(PublicSiteContent::default()),
            Value::Null,
        ),
    ] {
        let saved = content.is_some();
        update!(firm {
            phone: Some("1134567890".to_owned()),
            address: Some(address.to_owned()),
            public_site_content: content,
        })
        .await?;
        let phone = if saved { Value::Null } else { json!("(11) 3456-7890") };
        let page = app.get("/adm/site-identity").acting_as(&admin).await;
        page.assert_ok()
            .assert_inertia()
            .equals("website.saved", saved)
            .equals("website.phone", phone)
            .equals("website.address", suggested);
    }
    Ok(())
}

#[laravel::test]
async fn wrong_values_are_named_and_change_nothing(app: Application) -> laravel::Result<()> {
    let (firm, admin) = (seeded_firm().await?, seeded_user(ADMIN_EMAIL).await?);
    let many_lawyers: String = (1..=31).map(|number| format!("SP {number} Nome\n")).collect();
    for (field, value) in [
        ("phone", json!("123")),
        ("email", json!("contato")),
        ("address", json!("a".repeat(201))),
        ("office_hours", json!("a".repeat(81))),
        ("practice_areas", json!(["direito-espacial"])),
        ("lawyers", json!("SP 12345")),
        ("lawyers", json!("XX 12345 Ana Lima")),
        ("lawyers", json!(many_lawyers)),
    ] {
        let mut form = form();
        form[field] = value;
        app.put(format!("/adm/site-identity/{}/website", firm.id))
            .acting_as(&admin)
            .json(form)
            .await
            .assert_invalid(&[field]);
    }
    let after = Firm::find_or_fail(firm.id).await?;
    assert_eq!(after.public_site_content, firm.public_site_content);
    Ok(())
}

/// Another administrator removed the address and a lawyer. A tab that was opened before still has both.
#[laravel::test]
async fn an_older_tab_cannot_bring_removed_content_back(app: Application) -> laravel::Result<()> {
    let (firm, admin) = (seeded_firm().await?, seeded_user(ADMIN_EMAIL).await?);
    let path = format!("/adm/site-identity/{}/website", firm.id);
    let save = async |form: &Value| app.put(&path).acting_as(&admin).json(form.clone()).await;
    let first = form();
    save(&first).await.assert_redirect_to("/adm/site-identity");
    let mut removed = form();
    removed["revision"] = json!(1);
    removed["address"] = json!("");
    removed["lawyers"] = json!("SP 12345 Ana Lima");
    save(&removed).await.assert_redirect_to("/adm/site-identity");
    let saved = Firm::find_or_fail(firm.id).await?.public_site_content;

    let mut older_tab = form();
    older_tab["office_hours"] = json!("9h às 18h");
    for revision in [json!(1), json!(3), Value::Null] {
        older_tab["revision"] = revision;
        save(&older_tab).await.assert_invalid(&["revision"]);
    }
    let after = Firm::find_or_fail(firm.id).await?.public_site_content;
    assert_eq!(after, saved);
    assert_eq!(
        after.map(|content| (content.revision, content.address)),
        Some((2, None))
    );
    Ok(())
}

#[laravel::test]
async fn only_an_administrator_of_the_firm_changes_its_website(app: Application) -> laravel::Result<()> {
    let (firm, other) = (seeded_firm().await?, published_firm().await?);
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let lawyer = seeded_user("autonomo@gammarogoncalves.com.br").await?;
    let off = json!({ "action": "disable" });
    let (own, foreign) = (
        format!("/adm/site-identity/{}", firm.id),
        format!("/adm/site-identity/{}", other.id),
    );
    app.put(format!("{own}/website"))
        .json(form())
        .await
        .assert_unauthorized();
    app.post(format!("{own}/website-status"))
        .json(off.clone())
        .await
        .assert_unauthorized();
    for (user, target, status) in [(&lawyer, &own, 403), (&admin, &foreign, 404)] {
        let content = app.put(format!("{target}/website")).acting_as(user).json(form()).await;
        content.assert_status(status);
        let switch = app
            .post(format!("{target}/website-status"))
            .acting_as(user)
            .json(off.clone())
            .await;
        switch.assert_status(status);
    }
    for before in [firm, other] {
        let after = Firm::find_or_fail(before.id).await?;
        assert!(after.website_enabled);
        assert_eq!(after.public_site_content, before.public_site_content);
    }
    Ok(())
}

#[laravel::test]
async fn the_switch_turns_the_website_off_and_on_and_is_logged_once(app: Application) -> laravel::Result<()> {
    let (firm, admin) = (seeded_firm().await?, seeded_user(ADMIN_EMAIL).await?);
    let path = format!("/adm/site-identity/{}/website-status", firm.id);
    let switch = |action: &'static str| app.post(&path).acting_as(&admin).form([("action", action)]);
    for (action, status) in [("disable", 404), ("disable", 404), ("enable", 200), ("enable", 200)] {
        switch(action).await.assert_redirect_to("/adm/site-identity");
        get(&app, "localhost", "/contato").await.assert_status(status);
    }
    switch("other").await.assert_invalid(&["action"]);
    for action in ["firm.website_disabled", "firm.website_enabled"] {
        let log = ActivityLog::query()
            .filter(ActivityLog::action.eq(action))
            .get()
            .await?;
        assert_eq!(log.len(), 1, "{action}");
        assert_eq!((log[0].firm_id, log[0].user_id), (Some(firm.id), Some(admin.id)));
    }
    Ok(())
}

/// CED arts. 39, 44 and 46: the website names who is responsible and the OAB registration.
#[laravel::test]
async fn a_website_without_a_published_identity_stays_off(app: Application) -> laravel::Result<()> {
    let (mut firm, admin) = (seeded_firm().await?, seeded_user(ADMIN_EMAIL).await?);
    update!(firm {
        website_enabled: false,
        public_site_identity: None
    })
    .await?;
    app.post(format!("/adm/site-identity/{}/website-status", firm.id))
        .acting_as(&admin)
        .form([("action", "enable")])
        .await
        .assert_invalid(&["action"]);
    assert!(!Firm::find_or_fail(firm.id).await?.website_enabled);
    // Nobody waits for the forms of a website that is off, so the ERP does not ask for them on every page.
    app.get("/erp")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("siteIdentity.website_enabled", false);
    Ok(())
}
