//! Payments with a value that no key opens (#519): one lost event or charge takes nothing from the others, and a lost
//! key or token counts as not configured.

use super::*;
use crate::common::encrypted::{PLACEHOLDER, lose};

struct Desk {
    firm: Firm,
    admin: User,
    fake: payments::FakeProvider,
    fx: PixFixture,
}

async fn desk() -> laravel::Result<Desk> {
    let (firm, admin, membership_id) = setup().await?;
    let fake = payments::FakeProvider::default();
    let contact = payer(firm.id).await?;
    let fx = pix_fixture(firm.id, &admin, membership_id, contact.id, &fake, true).await?;
    Ok(Desk { firm, admin, fake, fx })
}

fn confirmed(desk: &Desk, id: &str) -> serde_json::Value {
    let charge = &desk.fx.provider_charge_id;
    json!({"id":id,"event":"PAYMENT_CONFIRMED","payment":{"id":charge,"value":100.00,"currency":"BRL"}})
}

async fn event_state(id: &str) -> laravel::Result<(i64, String, Option<String>)> {
    Ok(
        query!("SELECT id,status,last_error_code FROM payment_webhook_inbox WHERE provider_event_id={id}")
            .select_one_as::<(i64, String, Option<String>)>()
            .await?
            .expect("event"),
    )
}

#[laravel::test]
async fn a_lost_event_waits_and_the_next_one_is_still_processed(_: Application) -> laravel::Result<()> {
    let desk = desk().await?;
    let connection = payments::authenticate_webhook(&desk.fx.public_id, &desk.fx.token).await?;
    payments::receive_webhook(&connection, confirmed(&desk, "evt-perdido")).await?;
    lose(
        "payment_webhook_inbox",
        "payload_encrypted",
        event_state("evt-perdido").await?.0,
    )
    .await?;
    payments::receive_webhook(&connection, confirmed(&desk, "evt-legivel")).await?;

    payments::process_webhook_inbox(&desk.fake, 50).await?;

    let (_, status, code) = event_state("evt-perdido").await?;
    assert_eq!(
        (status.as_str(), code.as_deref()),
        ("pendente", Some("unreadable_payload"))
    );
    assert_eq!(event_state("evt-legivel").await?.1, "processado");
    Ok(())
}

#[laravel::test]
async fn a_lost_token_refuses_and_a_lost_key_charges_nobody(app: Application) -> laravel::Result<()> {
    let desk = desk().await?;
    let connections = "payment_provider_connections";
    lose(connections, "webhook_token_encrypted", desk.fx.connection_id).await?;
    lose(connections, "credentials_encrypted", desk.fx.connection_id).await?;

    let refused = payments::authenticate_webhook(&desk.fx.public_id, &desk.fx.token).await;
    assert_eq!(refused.err().map(|error| error.status().as_u16()), Some(401));
    let page = app.get(PAGE).acting_as(&desk.admin).await;
    page.assert_ok()
        .assert_inertia()
        .equals("connection.key_unreadable", true)
        .equals("connection.token_unreadable", true);
    Ok(())
}

/// The code to pay is only a flag on the page: nobody copies the words of the notice into a bank.
#[laravel::test]
async fn a_lost_payment_code_stays_in_the_list_and_is_never_a_text_to_copy(app: Application) -> laravel::Result<()> {
    let desk = desk().await?;
    lose("finance_charges", "payment_payload_encrypted", desk.fx.charge_id).await?;
    let page = app.get(PAGE).acting_as(&desk.admin).await;
    page.assert_ok()
        .assert_inertia()
        .equals("charges.0.id", desk.fx.charge_id)
        .equals("charges.0.payment_unreadable", true);
    assert!(!page.text().contains(PLACEHOLDER));
    assert_eq!(desk.firm.id, desk.fx.firm_id);
    Ok(())
}
