use super::{TITLES, account, contact, grant_permission, setup, title};
use crate::common::finance::{category, member_id};
use app::jobs::SweepCollectionReminders;
use app::models::Firm;
use app::services::{finance, finance_collection};
use laravel::db::query;
use laravel::model::create;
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
    app.post("/erp/financeiro/indices")
        .acting_as(&admin)
        .json(json!({"series":"taxa_legal","month":"2027-04-01","rate_ppm":"-123"}))
        .await
        .assert_redirect();
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(&admin)
        .json(json!({"multa_bps":1001,"encargos_mode":"legal","contratual_monthly_bps":null,"confirm_warning":false}))
        .await
        .assert_status(422);
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(&admin)
        .json(json!({"multa_bps":1001,"encargos_mode":"legal","contratual_monthly_bps":null,"confirm_warning":true}))
        .await
        .assert_redirect();
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(&admin)
        .json(json!({"multa_bps":2001,"encargos_mode":"legal","contratual_monthly_bps":null,"confirm_warning":false}))
        .await
        .assert_status(422);
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(&admin)
        .json(json!({"multa_bps":2001,"encargos_mode":"legal","contratual_monthly_bps":null,"confirm_warning":true}))
        .await
        .assert_redirect();
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(&admin)
        .json(json!({"multa_bps":10001,"encargos_mode":"nenhum","contratual_monthly_bps":null,"confirm_warning":true}))
        .await
        .assert_status(422);
    finance_collection::save_charges(firm.id, title_id, 0, "legal", None, true, admin.id).await?;

    let preview = app
        .get(format!(
            "{TITLES}/{title_id}/encargos?paid_on=2027-03-01&principal_cents=1000000"
        ))
        .acting_as(&admin)
        .await;
    preview.assert_ok();
    assert!(preview.text().contains("\"extra_cents\":\"30216\""));
    let titles_page = app.get(format!("{TITLES}?kind=receber")).acting_as(&admin).await;
    assert!(
        titles_page
            .text()
            .contains("Protesto de faturas, duplicatas e inscrição em cadastros de inadimplentes são vedados")
    );
    let page = titles_page.assert_ok().assert_inertia();
    assert!(page.prop("charge_previews.0.extra_cents").is_some());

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
    let mut title_ids = Vec::new();
    for (index, document) in docs.iter().enumerate() {
        let title_id = title(
            firm.id,
            &admin,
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

    let lead_id = contact(firm.id, "Prospecto sem cobrança", true, false).await?;
    query!("UPDATE contacts SET contact_type='lead' WHERE firm_id={firm.id} AND id={lead_id}")
        .update()
        .await?;
    let lead_title = title(
        firm.id,
        &admin,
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

    let missing_channel_id = contact(firm.id, "Cliente sem WhatsApp", true, false).await?;
    let missing_channel_title = title(
        firm.id,
        &admin,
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

    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(SweepCollectionReminders).await.assert_succeeded();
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
    let contact_id = contact(firm.id, "Cliente Quitado", true, false).await?;
    let account_id = account(firm.id, &admin, "Conta baixa").await?;
    let paid = title(
        firm.id,
        &admin,
        "receber",
        fees,
        10_000,
        "2027-03-01",
        Some(contact_id),
        None,
        "Quitado",
        None,
        Some(account_id),
    )
    .await?;
    let channels = vec!["email".to_owned()];
    finance_collection::save_reminders(firm.id, paid, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT status FROM collection_outbox WHERE firm_id={firm.id} AND title_id={paid}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("pendente")
    );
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
    assert_eq!(
        query!("SELECT status FROM collection_outbox WHERE firm_id={firm.id} AND title_id={paid}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelado")
    );

    let contact_cancelled = contact(firm.id, "Cliente Cancelado", true, false).await?;
    let cancelled = title(
        firm.id,
        &admin,
        "receber",
        fees,
        10_000,
        "2027-03-01",
        Some(contact_cancelled),
        None,
        "Cancelado",
        None,
        None,
    )
    .await?;
    finance_collection::save_reminders(firm.id, cancelled, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT status FROM collection_outbox WHERE firm_id={firm.id} AND title_id={cancelled}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("pendente")
    );
    finance::cancel_title(firm.id, cancelled, "Cancelamento de teste", admin.id).await?;
    assert_eq!(
        query!("SELECT status FROM collection_outbox WHERE firm_id={firm.id} AND title_id={cancelled}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelado")
    );
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT status FROM collection_outbox WHERE firm_id={firm.id} AND title_id={paid}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelado")
    );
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

#[laravel::test]
async fn routes_hide_foreign_ids_and_enforce_view_manage_permissions(app: Application) -> laravel::Result<()> {
    let (firm, admin, supervised, collaborator) = setup().await?;
    grant_permission(firm.id, supervised.id, "finance.view").await?;
    let other = create!(Firm::factory() { name: "Outra firma cash flow", slug: "outra-firma-cash-flow" }).await?;
    let foreign_member = query!("INSERT INTO firm_user(firm_id,user_id,profile_id,active) SELECT {other.id},{admin.id},id,true FROM profiles WHERE name='Administrator' RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let foreign_account = account(other.id, &admin, "Conta estrangeira cash flow").await?;
    let foreign_contact = contact(other.id, "Contato estrangeiro", true, false).await?;
    let foreign_title = title(
        other.id,
        &admin,
        "receber",
        category(other.id, "honorarios_contratuais").await?,
        10_000,
        "2027-03-01",
        Some(foreign_contact),
        None,
        "Título estrangeiro",
        None,
        None,
    )
    .await?;
    let _ = foreign_member;
    let foreign_index = finance_collection::save_index(other.id, None, "ipca", "2027-01-01", 0, admin.id).await?;

    app.get(format!(
        "{TITLES}/{foreign_title}/encargos?principal_cents=100&paid_on=2027-03-01"
    ))
    .acting_as(&admin)
    .await
    .assert_status(404);
    app.post("/erp/financeiro/indices")
        .acting_as(&admin)
        .json(json!({"id":foreign_index,"series":"ipca","month":"2027-01-01","rate_ppm":0}))
        .await
        .assert_status(404);
    app.post("/erp/financeiro/indices")
        .acting_as(&admin)
        .json(json!({"id":foreign_index,"series":false,"month":false,"rate_ppm":{}}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{foreign_title}/lembretes"))
        .acting_as(&admin)
        .json(json!({"offsets":[0],"channels":["email"],"timezone":"America/Sao_Paulo"}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{foreign_title}/lembretes"))
        .acting_as(&admin)
        .json(json!({"offsets":"not-an-array","channels":null,"timezone":false}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{foreign_title}/encargos"))
        .acting_as(&admin)
        .json(json!({"multa_bps":"not-an-integer"}))
        .await
        .assert_status(404);

    app.get(format!(
        "/erp/financeiro/fluxo-de-caixa?account_id={foreign_account}&from=invalid&until=invalid"
    ))
    .acting_as(&admin)
    .await
    .assert_status(404);

    app.get("/erp/financeiro/fluxo-de-caixa")
        .acting_as(&collaborator)
        .await
        .assert_status(403);
    app.post("/erp/financeiro/indices")
        .acting_as(&supervised)
        .json(json!({"series":"ipca","month":"2027-01-01","rate_ppm":0}))
        .await
        .assert_status(403);
    grant_permission(firm.id, supervised.id, "finance.manage").await?;
    app.post("/erp/financeiro/indices")
        .acting_as(&supervised)
        .json(json!({"series":"ipca","month":"2027-01-01","rate_ppm":0}))
        .await
        .assert_status(403);
    app.post(format!("{TITLES}/{foreign_title}/encargos"))
        .acting_as(&supervised)
        .json(json!({"multa_bps":0,"encargos_mode":"nenhum","contratual_monthly_bps":null,"confirm_warning":false}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{foreign_title}/lembretes"))
        .acting_as(&supervised)
        .json(json!({"offsets":[0],"channels":["email"],"timezone":"America/Sao_Paulo"}))
        .await
        .assert_status(404);
    let indices_page = app.get("/erp/financeiro/indices").acting_as(&supervised).await;
    indices_page.assert_ok().assert_inertia().equals("can_manage", false);
    Ok(())
}
