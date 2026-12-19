use app::models::{Contact, Firm, FirmUser, Profile, User};
use app::services::channel_capture::CaptureSender;
use app::services::contact_match_keys;
use app::services::contact_merge;
use app::services::crm_retention;
use app::services::lgpd_requests::export::build_contact_export_package;
use app::services::payments;
use app::support::blind_index::ContactMatchKind;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::find_match_once;

async fn seed_admin_for_firm(firm_id: i64) -> laravel::Result<(User, FirmUser)> {
    let user = create!(User::factory() {}).await?;
    let profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    let member = create!(FirmUser {
        firm_id,
        user_id: user.id,
        profile_id: profile.id,
        active: true,
    })
    .await?;
    Ok((user, member))
}

async fn count_firm_keys(firm_id: i64) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT count(*) FROM contact_match_keys WHERE firm_id = {firm_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    )
}

#[laravel::test]
async fn merge_transfers_match_keys_to_target_and_removes_source(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let (admin, member) = seed_admin_for_firm(firm.id).await?;
    let target = create!(Contact::factory() {
        firm_id: firm.id,
        email: Some("target@example.test".to_string()),
        phone: None::<String>,
    })
    .await?;
    let source = create!(Contact::factory() {
        firm_id: firm.id,
        email: Some("source@example.test".to_string()),
        phone: Some("11966665555".to_string()),
    })
    .await?;
    payments::save_payer_document(firm.id, source.id, "cpf", "52998224725", member.id, admin.id).await?;

    contact_merge::merge(&admin, firm.id, source.id, target.id).await?;

    let by_phone = contact_match_keys::lookup_db(firm.id, ContactMatchKind::PhoneBr, "+5511966665555").await?;
    assert_eq!(by_phone, vec![target.id]);
    let by_doc = contact_match_keys::lookup_db(firm.id, ContactMatchKind::Document, "52998224725").await?;
    assert_eq!(by_doc, vec![target.id]);
    let by_source_email =
        contact_match_keys::lookup_db(firm.id, ContactMatchKind::Email, "source@example.test").await?;
    assert!(by_source_email.is_empty());
    Ok(())
}

#[laravel::test]
async fn lead_erasure_clears_all_match_keys(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let (admin, _) = seed_admin_for_firm(firm.id).await?;
    let lead = create!(Contact::factory() {
        firm_id: firm.id,
        email: Some("erase-lead@example.test".to_string()),
        phone: Some("11955554444".to_string()),
    })
    .await?;
    assert_eq!(
        contact_match_keys::lookup_db(firm.id, ContactMatchKind::Email, "erase-lead@example.test").await?,
        vec![lead.id]
    );

    assert!(crm_retention::request_erasure(firm.id, lead.id, admin.id).await?);
    assert_eq!(count_firm_keys(firm.id).await?, 0);
    assert!(
        contact_match_keys::lookup_db(firm.id, ContactMatchKind::Email, "erase-lead@example.test")
            .await?
            .is_empty()
    );
    Ok(())
}

#[laravel::test]
async fn anonymisation_clears_match_keys_and_blocks_matching(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let client = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "client",
        email: Some("anon-client@example.test".to_string()),
        phone: Some("11944443333".to_string()),
    })
    .await?;
    db::transaction(async |tx| {
        tx.query("UPDATE contacts SET anonymized_at = now() WHERE firm_id = $1 AND id = $2")
            .bind(firm.id)
            .bind(client.id)
            .update()
            .await?;
        contact_match_keys::recompute_for_contact(tx, firm.id, client.id).await
    })
    .await?;

    assert_eq!(count_firm_keys(firm.id).await?, 0);
    let sender = CaptureSender {
        email: Some("anon-client@example.test".into()),
        phone: Some("11944443333".into()),
        ..Default::default()
    };
    assert!(find_match_once(firm.id, &sender).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn backfill_command_populates_preexisting_contacts_idempotently(app: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let c1 = create!(Contact::factory() {
        firm_id: firm.id,
        email: Some("backfill1@example.test".to_string()),
        phone: Some("11933332222".to_string()),
    })
    .await?;
    let c2 = create!(Contact::factory() {
        firm_id: firm.id,
        email: Some("backfill2@example.test".to_string()),
    })
    .await?;
    db::query!("DELETE FROM contact_match_keys WHERE firm_id = {firm.id}")
        .delete()
        .await?;
    assert_eq!(count_firm_keys(firm.id).await?, 0);

    app.command("contacts:backfill-match-keys").await.assert_successful();
    let count_first = count_firm_keys(firm.id).await?;
    assert_eq!(count_first, 4);
    assert_eq!(
        contact_match_keys::lookup_db(firm.id, ContactMatchKind::Email, "backfill1@example.test").await?,
        vec![c1.id]
    );
    assert_eq!(
        contact_match_keys::lookup_db(firm.id, ContactMatchKind::Email, "backfill2@example.test").await?,
        vec![c2.id]
    );

    app.command("contacts:backfill-match-keys").await.assert_successful();
    assert_eq!(count_firm_keys(firm.id).await?, count_first);
    Ok(())
}

#[laravel::test]
async fn lgpd_export_never_includes_raw_match_key_indexes(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let contact = create!(Contact::factory() {
        firm_id: firm.id,
        email: Some("export-privacy@example.test".to_string()),
        phone: Some("11922221111".to_string()),
    })
    .await?;
    let key_indexes: Vec<(String,)> =
        db::query!("SELECT key_index FROM contact_match_keys WHERE firm_id = {firm.id} AND contact_id = {contact.id}")
            .select_as()
            .await?;
    assert!(!key_indexes.is_empty());

    let package = build_contact_export_package(firm.id, contact.id).await?;
    let serialized = serde_json::to_string(&package)?;
    for (index,) in key_indexes {
        assert!(!serialized.contains(&index), "LGPD export leaked match key index");
    }
    Ok(())
}
