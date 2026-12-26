//! A secret, a CPF or a number that no key opens (#519): the other companies are listed, and nothing that cannot be taken
//! back begins.

use super::failures::open_communication;
use super::*;
use crate::common::encrypted::{PLACEHOLDER, lose, lost, stored};

async fn other_company(w: &World) -> laravel::Result<DomicilioClient> {
    // Both would be stored with the same CNPJ.
    db::query!("UPDATE domicilio_clients SET cnpj = '11444777000161' WHERE id = {w.client.id}")
        .update()
        .await?;
    let mut client = seed_ready_client(w.firm_a.id, w.autonomous.id).await?;
    update!(client {
        cnpj: "00000000000191",
        legal_name: "Segunda Empresa Ltda.",
    })
    .await?;
    Ok(client)
}

async fn representative(client: &DomicilioClient) -> laravel::Result<DomicilioRepresentative> {
    DomicilioRepresentative::query()
        .filter(DomicilioRepresentative::domicilio_client_id.eq(client.id))
        .first_or_fail()
        .await
}

async fn credential(client: &DomicilioClient) -> laravel::Result<DomicilioCredential> {
    Ok(DomicilioCredential::for_client(client.id).await?.expect("credential"))
}

fn with_item(w: &World) {
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
}

#[laravel::test]
async fn a_lost_secret_is_not_configured_and_the_other_company_is_listed(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    let second = other_company(&w).await?;
    lose("domicilio_credentials", "secret", credential(&w.client).await?.id).await?;
    with_item(&w);
    let summary = sync_all(&*w.fake, date(2027, 3, 8)).await?;
    assert_eq!((summary.clients, summary.failed_clients, summary.new), (2, 1, 1));

    let first = DomicilioClient::find_or_fail(w.client.id).await?;
    let reason = "As credenciais da API guardadas estão ilegíveis. Cadastre-as de novo.";
    assert_eq!(first.last_list_error.as_deref(), Some(reason));
    assert_eq!(DomicilioClient::find_or_fail(second.id).await?.last_list_error, None);

    let page = app
        .get(format!("/erp/juridico/domicilio/{}", w.client.id))
        .acting_as(&w.admin)
        .await;
    page.assert_ok()
        .assert_nothing_reported()
        .assert_inertia()
        .equals("credential.present", true)
        .equals("credential.unreadable", true);
    app.put(format!("/erp/juridico/domicilio/{}/credenciais", w.client.id))
        .acting_as(&w.admin)
        .json(json!({ "client_id": "cliente-api", "client_secret": "outro-segredo" }))
        .await
        .assert_redirect();
    assert!(credential(&w.client).await?.secret_for_api().is_ok());
    Ok(())
}

/// Another active representative answers for the company; without one, the company is not listed and says why.
#[laravel::test]
async fn a_lost_cpf_is_passed_over(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    lose("domicilio_representatives", "cpf", representative(&w.client).await?.id).await?;
    with_item(&w);
    let summary = sync_all(&*w.fake, date(2027, 3, 8)).await?;
    assert_eq!((summary.failed_clients, summary.new), (1, 0));
    let error = DomicilioClient::find_or_fail(w.client.id).await?.last_list_error;
    assert!(error.is_some_and(|error| error.starts_with("O CPF guardado do representante está ilegível.")));
    app.get(format!("/erp/juridico/domicilio/{}", w.client.id))
        .acting_as(&w.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("representatives.0.cpf_unreadable", true);

    create!(DomicilioRepresentative {
        firm_id: w.firm_a.id,
        domicilio_client_id: w.client.id,
        user_id: w.admin.id,
        cpf: CPF.to_string(),
        cpf_hint: "25",
    })
    .await?;
    let summary = sync_all(&*w.fake, date(2027, 3, 8)).await?;
    assert_eq!((summary.failed_clients, summary.new), (0, 1));
    Ok(())
}

/// The ciência cannot be taken back: a value that is missing for it is found before the request.
#[laravel::test]
async fn nothing_is_opened_while_a_value_for_it_is_lost(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    with_item(&w);
    sync(&w, date(2027, 3, 8)).await;
    let columns = [
        (
            "domicilio_communications",
            "source_process",
            communication("C-1").await.id,
        ),
        ("domicilio_credentials", "secret", credential(&w.client).await?.id),
        ("domicilio_representatives", "cpf", representative(&w.client).await?.id),
    ];
    for (table, column, id) in columns {
        let before = stored(table, column, id).await?;
        lose(table, column, id).await?;
        open_communication(&app, &w).await.assert_invalid(&["confirmed"]);
        let c = communication("C-1").await;
        assert_eq!((c.opened_at, c.opening_claimed_at), (None, None), "{table}");
        put_back(table, column, id, before).await?;
    }
    assert!(!w.fake.calls().iter().any(|call| matches!(call, FakeCall::Open { .. })));
    open_communication(&app, &w).await.assert_redirect();
    assert!(communication("C-1").await.opened_at.is_some());
    Ok(())
}

async fn put_back(table: &str, column: &str, id: i64, value: Option<String>) -> laravel::Result<()> {
    let sql = format!("UPDATE {table} SET {column} = $1 WHERE id = $2");
    db::transaction(async |tx| {
        tx.query(db::AssertSqlSafe(sql.clone()))
            .bind(value.clone())
            .bind(id)
            .update()
            .await
    })
    .await?;
    Ok(())
}

/// The list and the page open. The number comes back with the next listing, because the portal sends it again.
#[laravel::test]
async fn a_lost_number_is_named_and_listed_again(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    with_item(&w);
    sync(&w, date(2027, 3, 8)).await;
    db::query!("UPDATE domicilio_communications SET legal_case_id = NULL")
        .update()
        .await?;
    let id = communication("C-1").await.id;
    lose("domicilio_communications", "source_process", id).await?;
    let content = lost()?;
    db::query!("UPDATE domicilio_communications SET content = {content}, opened_at = now() WHERE id = {id}")
        .update()
        .await?;

    let list = app.get("/erp/juridico/domicilio").acting_as(&w.admin).await;
    list.assert_ok()
        .assert_nothing_reported()
        .assert_inertia()
        .equals("communications.0.case_number", PLACEHOLDER);
    app.get(format!("/erp/juridico/domicilio/comunicacoes/{id}"))
        .acting_as(&w.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("content", Value::Null)
        .equals("content_unreadable", true);

    sync(&w, date(2027, 3, 8)).await;
    assert_eq!(communication("C-1").await.process_number(), Ok("00012340320268260100"));
    Ok(())
}
