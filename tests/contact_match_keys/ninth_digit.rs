//! One mobile number, written with and without the ninth digit (#519).

use app::models::ChannelCaptureEntry;

use super::*;

const OLD_FORM: &str = "553177770011";
const NEW_FORM: &str = "(31) 97777-0011";

async fn contact_with_phone(firm_id: i64, phone: &str) -> laravel::Result<Contact> {
    create!(Contact::factory() {
        firm_id,
        phone: Some(phone.to_string()),
    })
    .await
}

fn caller(phone: &str) -> CaptureSender {
    CaptureSender {
        phone: Some(phone.into()),
        ..Default::default()
    }
}

#[laravel::test]
async fn whatsapp_finds_the_contact_and_keeps_the_number_of_meta(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let maria = contact_with_phone(firm.id, NEW_FORM).await?;

    let thread = deliver_whatsapp_and_load_thread(firm.id, "pn-nine", "wamid.nine", OLD_FORM).await?;

    assert_eq!(thread.contact_id, Some(maria.id));
    assert_eq!(
        normalize_whatsapp_phone(crate::common::encrypted::text(&thread.phone_encrypted)),
        OLD_FORM
    );
    assert_eq!(Contact::query().filter(Contact::firm_id.eq(firm.id)).count().await?, 1);
    Ok(())
}

#[laravel::test]
async fn a_landline_gets_no_ninth_digit(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let office = contact_with_phone(firm.id, "(31) 3277-0011").await?;

    let hit = find_match_once(firm.id, &caller("553132770011")).await?;
    assert_eq!(hit.map(|m| m.primary_contact_id), Some(office.id));
    assert!(find_match_once(firm.id, &caller("(31) 93277-0011")).await?.is_none());
    Ok(())
}

async fn all_keys(firm_id: i64) -> laravel::Result<Vec<(i64, String, String)>> {
    db::query!(
        "SELECT contact_id, kind, key_index FROM contact_match_keys
         WHERE firm_id = {firm_id} ORDER BY contact_id, kind, key_index"
    )
    .select_as()
    .await
}

/// The keys written before this change hold the old form. The command of the deploy makes them again.
#[laravel::test]
async fn the_backfill_command_remakes_the_old_keys(app: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let old = contact_with_phone(firm.id, OLD_FORM).await?;
    for (kind, value) in [
        (ContactMatchKind::PhoneWa, OLD_FORM),
        (ContactMatchKind::PhoneBr, "+553177770011"),
    ] {
        let (index, kind) = (
            app::support::blind_index::contact_match_index(firm.id, kind, value)?,
            kind.as_str(),
        );
        db::query!(
            "UPDATE contact_match_keys SET key_index = {index}
             WHERE firm_id = {firm.id} AND contact_id = {old.id} AND kind = {kind}"
        )
        .update()
        .await?;
    }
    assert!(find_match_once(firm.id, &caller(NEW_FORM)).await?.is_none());

    app.command("contacts:backfill-match-keys").await.assert_successful();
    let first_run = all_keys(firm.id).await?;
    app.command("contacts:backfill-match-keys").await.assert_successful();
    assert_eq!(all_keys(firm.id).await?, first_run);

    let hit = find_match_once(firm.id, &caller(NEW_FORM)).await?;
    assert_eq!(hit.map(|m| m.primary_contact_id), Some(old.id));
    let old_keys = contact_match_keys::lookup_db(firm.id, ContactMatchKind::PhoneWa, OLD_FORM).await?;
    assert!(old_keys.is_empty());
    Ok(())
}

/// Two contacts of one person from before this change: nobody merges them, the next entry only points at both.
#[laravel::test]
async fn existing_doubles_are_shown_and_never_merged(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let first = contact_with_phone(firm.id, NEW_FORM).await?;
    let second = contact_with_phone(firm.id, OLD_FORM).await?;

    let entry = CapturePayload::default();
    let outcome =
        app::services::channel_capture::capture(firm.id, CaptureChannel::WebsiteForm, caller(NEW_FORM), entry).await?;

    assert!(outcome.created_contact && outcome.potential_duplicate);
    let entry = ChannelCaptureEntry::find_or_fail(outcome.entry_id).await?;
    let mut shown: Vec<i64> = serde_json::from_value(entry.duplicate_candidate_ids).unwrap();
    shown.sort_unstable();
    assert_eq!(shown, [first.id, second.id]);
    assert_eq!(Contact::query().filter(Contact::firm_id.eq(firm.id)).count().await?, 3);
    Ok(())
}
