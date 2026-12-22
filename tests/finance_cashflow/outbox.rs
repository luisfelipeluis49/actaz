use super::{TITLES, account, contact, setup, title};
use crate::common::finance::{category, member_id};
use app::jobs::SweepCollectionReminders;
use app::models::{Firm, User};
use app::services::{finance, finance_collection};
use laravel::db::query;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

#[laravel::test]
async fn charge_configuration_preview_and_audit_metadata_are_enforced(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let title_id = title(
        firm.id,
        &admin,
        "receber",
        fees,
        1_000_000,
        "2027-01-01",
        None,
        None,
        "Honorários",
        Some("DOC-48"),
        None,
    )
    .await?;
    seed_legal_and_ipca_indices(&firm, &admin).await?;
    assert_charge_validation(&app, &admin, title_id).await;
    finance_collection::save_charges(firm.id, title_id, 0, "legal", None, true, admin.id).await?;
    assert_charge_preview(&app, &admin, title_id).await;
    assert_charge_audit(&firm, title_id).await?;
    Ok(())
}

async fn seed_legal_and_ipca_indices(firm: &Firm, admin: &User) -> laravel::Result<()> {
    for (series, month, rate) in [
        ("ipca", "2027-01-01", 12_000),
        ("ipca", "2027-02-01", 0),
        ("ipca", "2027-03-01", 0),
        ("taxa_legal", "2027-01-01", 9_000),
        ("taxa_legal", "2027-02-01", 9_000),
        ("taxa_legal", "2027-03-01", 0),
    ] {
        finance_collection::save_index(firm.id, None, series, month, rate, admin.id).await?;
    }
    Ok(())
}

async fn assert_charge_validation(app: &Application, admin: &User, title_id: i64) {
    app.post("/erp/financeiro/indices")
        .acting_as(admin)
        .json(json!({"series":"taxa_legal","month":"2027-04-01","rate_ppm":"-123"}))
        .await
        .assert_redirect();
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(admin)
        .json(json!({"multa_bps":1001,"encargos_mode":"legal","contratual_monthly_bps":null,"confirm_warning":false}))
        .await
        .assert_status(422);
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(admin)
        .json(json!({"multa_bps":1001,"encargos_mode":"legal","contratual_monthly_bps":null,"confirm_warning":true}))
        .await
        .assert_redirect();
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(admin)
        .json(json!({"multa_bps":2001,"encargos_mode":"legal","contratual_monthly_bps":null,"confirm_warning":false}))
        .await
        .assert_status(422);
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(admin)
        .json(json!({"multa_bps":2001,"encargos_mode":"legal","contratual_monthly_bps":null,"confirm_warning":true}))
        .await
        .assert_redirect();
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(admin)
        .json(json!({"multa_bps":10001,"encargos_mode":"nenhum","contratual_monthly_bps":null,"confirm_warning":true}))
        .await
        .assert_status(422);
}

async fn assert_charge_preview(app: &Application, admin: &User, title_id: i64) {
    let preview = app
        .get(format!(
            "{TITLES}/{title_id}/encargos?paid_on=2027-03-01&principal_cents=1000000"
        ))
        .acting_as(admin)
        .await;
    preview.assert_ok();
    assert!(preview.text().contains("\"extra_cents\":\"30216\""));
    let titles_page = app.get(format!("{TITLES}?kind=receber")).acting_as(admin).await;
    assert!(
        titles_page
            .text()
            .contains("Protesto de faturas, duplicatas e inscrição em cadastros de inadimplentes são vedados")
    );
    let page = titles_page.assert_ok().assert_inertia();
    assert!(page.prop("charge_previews.0.extra_cents").is_some());
}

async fn assert_charge_audit(firm: &Firm, title_id: i64) -> laravel::Result<()> {
    let audit = query!("SELECT action,metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={title_id} AND action='finance.title.charges_saved'")
        .select_one_as::<(String, serde_json::Value)>()
        .await?
        .unwrap();
    assert_eq!(audit, ("finance.title.charges_saved".into(), json!({"kind":"receber"})));
    let index_audit = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.economic_index.saved' ORDER BY id LIMIT 1")
        .scalar::<serde_json::Value>()
        .await?
        .unwrap();
    assert_eq!(index_audit, json!({"kind":"ipca"}));
    Ok(())
}

#[laravel::test]
async fn outbox_references_only_title_ids_and_skips_nonclient_or_missing_recipients(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let client_id = contact(firm.id, "Cliente Teste Seguro", true, false).await?;
    let docs = [
        "00000011120258000000",
        "Processo 4000001-11.2027.8.26.0100",
        "Parte contrária: Fulano de Tal",
    ];
    let title_ids = seed_document_titles(&firm, &admin, fees, client_id, docs).await?;
    let lead_title = seed_lead_title(&firm, &admin, fees).await?;
    let missing_channel_title = seed_missing_channel_title(&firm, &admin, fees).await?;
    sweep_twice(&app).await;
    assert_document_outbox_redacted(&firm, &title_ids, docs).await?;
    assert_skipped_recipients(&firm, lead_title, missing_channel_title).await?;
    Ok(())
}

async fn sweep_twice(app: &Application) {
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(SweepCollectionReminders).await.assert_succeeded();
}

async fn seed_document_titles(
    firm: &Firm,
    admin: &User,
    fees: i64,
    client_id: i64,
    docs: [&str; 3],
) -> laravel::Result<Vec<i64>> {
    let mut title_ids = Vec::new();
    for (index, document) in docs.iter().enumerate() {
        let title_id = title(
            firm.id,
            admin,
            "receber",
            fees,
            12_345,
            "2027-03-01",
            Some(client_id),
            None,
            &format!("Título de teste {index}"),
            Some(document),
            None,
        )
        .await?;
        finance_collection::save_reminders(
            firm.id,
            title_id,
            &[0],
            &["email".to_owned()],
            "America/Sao_Paulo",
            admin.id,
        )
        .await?;
        title_ids.push(title_id);
    }
    Ok(title_ids)
}

async fn seed_lead_title(firm: &Firm, admin: &User, fees: i64) -> laravel::Result<i64> {
    let lead_id = contact(firm.id, "Prospecto sem cobrança", true, false).await?;
    query!("UPDATE contacts SET contact_type='lead' WHERE firm_id={firm.id} AND id={lead_id}")
        .update()
        .await?;
    let lead_title = title(
        firm.id,
        admin,
        "receber",
        fees,
        10_000,
        "2027-03-01",
        Some(lead_id),
        None,
        "Título de prospecto",
        Some("DOC-LEAD"),
        None,
    )
    .await?;
    finance_collection::save_reminders(
        firm.id,
        lead_title,
        &[0],
        &["email".to_owned()],
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;
    Ok(lead_title)
}

async fn seed_missing_channel_title(firm: &Firm, admin: &User, fees: i64) -> laravel::Result<i64> {
    let missing_channel_id = contact(firm.id, "Cliente sem WhatsApp", true, false).await?;
    let missing_channel_title = title(
        firm.id,
        admin,
        "receber",
        fees,
        10_000,
        "2027-03-01",
        Some(missing_channel_id),
        None,
        "Título sem telefone",
        Some("DOC-NO-PHONE"),
        None,
    )
    .await?;
    finance_collection::save_reminders(
        firm.id,
        missing_channel_title,
        &[0],
        &["whatsapp".to_owned()],
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;
    Ok(missing_channel_title)
}

async fn assert_document_outbox_redacted(firm: &Firm, title_ids: &[i64], docs: [&str; 3]) -> laravel::Result<()> {
    for (title_id, document) in title_ids.iter().zip(docs) {
        let (subject, body) =
            query!("SELECT subject,body FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id}")
                .select_one_as::<(String, String)>()
                .await?
                .unwrap();
        assert!(subject.contains(&format!("Título nº {title_id}")));
        assert!(body.contains(&format!("Título nº {title_id}")));
        assert!(!subject.contains(document));
        assert!(!body.contains(document));
    }
    Ok(())
}

async fn assert_skipped_recipients(firm: &Firm, lead_title: i64, missing_channel_title: i64) -> laravel::Result<()> {
    for (title_id, channel) in [(lead_title, "email"), (missing_channel_title, "whatsapp")] {
        assert_eq!(
            query!("SELECT status FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id} AND channel={channel}")
                .scalar::<String>()
                .await?
                .as_deref(),
            Some("sem_destinatario")
        );
        assert_eq!(
            query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id}")
                .scalar::<i64>()
                .await?
                .unwrap(),
            0
        );
    }
    Ok(())
}

#[laravel::test]
async fn paid_and_cancelled_titles_stop_reminders_and_cancel_queued_outbox(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let (paid, account_id) = seed_paid_title(&firm, &admin, fees).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_outbox_status(&firm, paid, "pendente").await?;
    settle_paid_title(&firm, &admin, paid, account_id).await?;
    assert_outbox_status(&firm, paid, "cancelado").await?;
    let cancelled = seed_cancelled_title(&firm, &admin, fees).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_outbox_status(&firm, cancelled, "pendente").await?;
    finance::cancel_title(firm.id, cancelled, "Cancelamento de teste", admin.id).await?;
    assert_outbox_status(&firm, cancelled, "cancelado").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_outbox_status(&firm, paid, "cancelado").await?;
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={cancelled}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        1
    );
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={paid}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
    Ok(())
}

async fn seed_paid_title(firm: &Firm, admin: &User, fees: i64) -> laravel::Result<(i64, i64)> {
    let contact_id = contact(firm.id, "Cliente Quitado", true, false).await?;
    let account_id = account(firm.id, admin, "Conta baixa").await?;
    let paid = title(
        firm.id,
        admin,
        "receber",
        fees,
        10_000,
        "2027-03-10",
        Some(contact_id),
        None,
        "Quitado",
        None,
        Some(account_id),
    )
    .await?;
    let channels = vec!["email".to_owned()];
    finance_collection::save_reminders(firm.id, paid, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    Ok((paid, account_id))
}

async fn assert_outbox_status(firm: &Firm, title_id: i64, expected: &str) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT status FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some(expected)
    );
    Ok(())
}

async fn settle_paid_title(firm: &Firm, admin: &User, paid: i64, account_id: i64) -> laravel::Result<()> {
    finance::settle_title(
        firm.id,
        paid,
        finance::NewSettlement {
            account_id,
            principal_cents: 10_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-10",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

async fn seed_cancelled_title(firm: &Firm, admin: &User, fees: i64) -> laravel::Result<i64> {
    let contact_cancelled = contact(firm.id, "Cliente Cancelado", true, false).await?;
    let cancelled = title(
        firm.id,
        admin,
        "receber",
        fees,
        10_000,
        "2027-03-10",
        Some(contact_cancelled),
        None,
        "Cancelado",
        None,
        None,
    )
    .await?;
    let channels = vec!["email".to_owned()];
    finance_collection::save_reminders(firm.id, cancelled, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    Ok(cancelled)
}
