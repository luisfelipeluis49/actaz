//! What can be read back about a filing (#457): a second number from the court and the reason of a discarded
//! send, on the package page and in the copy of the data a client may ask for.

use app::models::{Contact, FilingPackage, User};
use app::services::lgpd_requests::export::{ExportPackage, build_contact_export_package, render_readable_summary};
use laravel::crypt;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::{AutoFilingFixture, prepare_confirmed_package, setup_fixture};

const REASON: &str = "Consultei os autos e a petição não consta.";

async fn set_filed_with_history(pkg: &FilingPackage) -> laravel::Result<()> {
    let (own, other, reason) = (
        crypt::encrypt_string("PROT-OWN-1")?,
        crypt::encrypt_string("PROT-OTHER-2")?,
        crypt::encrypt_string(REASON)?,
    );
    db::query!(
        "UPDATE filing_packages
         SET status = 'filed', filed_at = NOW(), protocol_number_encrypted = {own}, court_checked_at = NOW(),
             court_check_reason_encrypted = {reason}
         WHERE id = {pkg.id}"
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO filing_attempts (firm_id, filing_package_id, filer_channel, status, protocol_number_encrypted)
         VALUES ({pkg.firm_id}, {pkg.id}, 'pje_mni', 'handoff_required', {other})"
    )
    .insert()
    .await?;
    Ok(())
}

#[laravel::test]
async fn the_page_shows_the_other_number_and_the_reason(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(true).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Two numbers").await?;
    set_filed_with_history(&pkg).await?;
    let url = format!("/erp/juridico/peticionamento/{}", pkg.id);

    let page = app.get(&url).acting_as(&fx.lawyer).header("x-inertia", "true").await;
    page.assert_ok();
    let page: Value = serde_json::from_str(&page.text())?;
    let package = &page["props"]["package"];
    assert_eq!(package["protocol_number"], "PROT-OWN-1");
    assert_eq!(package["other_court_numbers"], json!(["PROT-OTHER-2"]));
    assert_eq!(package["court_check_reason"], REASON);
    assert_eq!(page["props"]["attempts"][0]["court_numbers"], json!(["PROT-OTHER-2"]));

    // The case is sealed and this person is not on its team.
    let stranger = other_member(&fx).await?;
    let refused = app.get(&url).acting_as(&stranger).header("x-inertia", "true").await;
    refused.assert_status(404);
    assert!(!refused.text().contains("PROT-OTHER-2"));
    Ok(())
}

async fn other_member(fx: &AutoFilingFixture) -> laravel::Result<User> {
    let user = create!(User::factory() {}).await?;
    let profile = crate::common::members::seeded_profile("AutonomousLawyer").await?;
    crate::common::members::add_member(&fx.firm, &user, profile.id).await?;
    Ok(user)
}

async fn export_of(fx: &AutoFilingFixture, contact: &Contact) -> laravel::Result<(ExportPackage, String)> {
    let package = build_contact_export_package(fx.firm.id, contact.id).await?;
    let text = render_readable_summary(&package);
    Ok((package, text))
}

#[laravel::test]
async fn the_copy_for_the_client_has_the_reason_only_for_a_case_that_is_not_sealed(
    _app: Application,
) -> laravel::Result<()> {
    let mut fx = setup_fixture(false).await?;
    let contact = create!(Contact::factory() {
        firm_id: fx.firm.id,
        contact_type: "client",
    })
    .await?;
    db::query!("UPDATE legal_cases SET contact_id = {contact.id} WHERE id = {fx.legal_case.id}")
        .update()
        .await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Internal title of the package").await?;
    let (before, _) = export_of(&fx, &contact).await?;
    assert!(
        before.court_filings.is_empty(),
        "a package that was never sent is internal work"
    );

    set_filed_with_history(&pkg).await?;
    let (after, text) = export_of(&fx, &contact).await?;
    let [filing] = after.court_filings.as_slice() else {
        panic!("one filing");
    };
    assert_eq!(filing.protocol_number.as_deref(), Some("PROT-OWN-1"));
    assert_eq!(filing.discard_reason.as_deref(), Some(REASON));
    assert!(text.contains("PROT-OWN-1") && text.contains(REASON));
    let raw = serde_json::to_string(&after)?;
    assert!(!raw.contains("Internal title") && !raw.contains("PROT-OTHER-2"));

    fx.legal_case = app::models::LegalCase::find_or_fail(fx.legal_case.id).await?;
    fx.legal_case.seal(fx.admin.id).await?;
    let (sealed, text) = export_of(&fx, &contact).await?;
    assert!(sealed.court_filings.is_empty());
    assert!(!text.contains(REASON));
    Ok(())
}
