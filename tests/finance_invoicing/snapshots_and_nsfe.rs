use super::*;
use crate::common::finance::{category, user};
use crate::common::pdf::fake_renderer;

async fn assert_sealed_draft_routes_are_hidden(
    app: &Application,
    manager: &User,
    (client_id, entry, draft, item): (i64, i64, i64, i64),
) {
    let malformed_hidden_draft = app
        .post("/erp/financeiro/faturamento")
        .acting_as(manager)
        .json(json!({"client_id":client_id,"time_entry_ids":[entry],"competence_month":"not-a-month"}))
        .await;
    malformed_hidden_draft.assert_status(404);
    app.delete(format!("/erp/financeiro/faturamento/{draft}/itens/{item}"))
        .acting_as(manager)
        .await
        .assert_status(404);
    let hidden_emit = app
        .post(format!("/erp/financeiro/faturamento/{draft}/emissao"))
        .acting_as(manager)
        .json(json!({"category_id":"malformed","due_on":"bad"}))
        .await;
    hidden_emit.assert_status(404);
}

#[laravel::test]
async fn draft_authorization_hides_case_items_and_restricts_manual_lines(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let manager = user("supervisionado").await?;
    grant_finance_permission(firm.id, manager.id, "finance.manage").await?;
    let mut sealed_case = LegalCase::find_or_fail(case.id).await?;
    sealed_case.seal(admin.id).await?;
    let entry = approved_entry(firm.id, admin.id, sealed_case.id, 20_000).await?;
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-06-01", false, None, None, admin.id).await?;
    let item = query!("SELECT id FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft} AND kind='tempo'")
        .scalar::<i64>()
        .await?
        .unwrap();

    assert_sealed_draft_routes_are_hidden(&app, &manager, (client.id, entry, draft, item)).await;

    let admin_manual = invoicing::add_manual_item(firm.id, draft, "Linha administrativa", "10,00", admin.id).await?;
    app.post(format!("/erp/financeiro/faturamento/{draft}/itens/manuais"))
        .acting_as(&manager)
        .json(json!({"description":"Sem permissão","amount_brl":"10,00"}))
        .await
        .assert_status(403);
    app.delete(format!("/erp/financeiro/faturamento/{draft}/itens/{admin_manual}"))
        .acting_as(&manager)
        .await
        .assert_status(403);
    Ok(())
}

async fn assert_client_document_uses_snapshots(app: &Application, admin: &User, draft: i64) {
    let list_response = app.get("/erp/financeiro/faturamento").acting_as(admin).await;
    list_response
        .assert_ok()
        .assert_header("cache-control", "private, no-store");
    assert!(list_response.assert_inertia().page().encrypt_history);
    let client_response = app
        .get(format!("/erp/financeiro/faturamento/{draft}/cliente"))
        .acting_as(admin)
        .await;
    client_response
        .assert_ok()
        .assert_header("cache-control", "private, no-store");
    let client_page = client_response.assert_inertia();
    assert!(client_page.page().encrypt_history);
    assert_eq!(client_page.prop("items.0.case_label").unwrap(), "CN-SNAPSHOT-45");
    assert_eq!(client_page.prop("items.0.band").unwrap(), "Associado pleno");
    assert_eq!(client_page.prop("items.0.worked_on").unwrap(), "2027-02-01");
    assert_eq!(client_page.prop("items.0.minutes").unwrap(), 60);
    assert_eq!(client_page.prop("invoice.total_minutes").unwrap(), 60);
    assert!(
        client_page
            .prop("items.0.case_label")
            .unwrap()
            .as_str()
            .unwrap()
            .contains("CN-")
    );
    assert!(
        !client_page
            .prop("items.0.case_label")
            .unwrap()
            .as_str()
            .unwrap()
            .contains("title")
    );
}

async fn assert_cancelled_document_keeps_original_lines(app: &Application, admin: &User, draft: i64) {
    let old_document = app
        .get(format!("/erp/financeiro/faturamento/{draft}/cliente"))
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(old_document.prop("invoice.status").unwrap(), "cancelada");
    assert_eq!(old_document.prop("items.0.minutes").unwrap(), 60);
    assert_eq!(old_document.prop("items.0.worked_on").unwrap(), "2027-02-01");
    assert_eq!(old_document.prop("items.0.amount_cents").unwrap(), "35000");
}

async fn draft_with_internal_text(firm_id: i64, admin_id: i64, client_id: i64, entry: i64) -> laravel::Result<i64> {
    invoicing::create_draft(
        firm_id,
        client_id,
        &[entry],
        "2027-06-01",
        false,
        None,
        Some("Texto interno"),
        admin_id,
    )
    .await
}

#[laravel::test]
async fn client_document_uses_immutable_snapshots_and_private_encrypted_history(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    query!("UPDATE legal_cases SET case_number='CN-SNAPSHOT-45',title='Never expose this live case title' WHERE firm_id={firm.id} AND id={case.id}")
        .update().await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 35_000).await?;
    let category = category(firm.id, "honorarios_contratuais").await?;
    let draft = draft_with_internal_text(firm.id, admin.id, client.id, entry).await?;
    invoicing::emit(firm.id, draft, category, "2027-06-30", "2027-06-01", admin.id).await?;
    query!("UPDATE legal_cases SET case_number='CN-LIVE-CHANGED',title='Changed title' WHERE firm_id={firm.id} AND id={case.id}")
        .update().await?;
    assert_client_document_uses_snapshots(&app, &admin, draft).await;
    invoicing::cancel(firm.id, draft, "cancelamento teste", admin.id).await?;
    app.post(format!("/erp/horas/{entry}/reabrir"))
        .acting_as(&admin)
        .await
        .assert_redirect();
    app.put(format!("/erp/horas/{entry}"))
        .acting_as(&admin)
        .json(json!({"worked_on":"2027-02-03","duration":"90","description":"Reaberta após cancelamento"}))
        .await
        .assert_redirect();
    assert_cancelled_document_keeps_original_lines(&app, &admin, draft).await;
    assert!(
        query!("SELECT cancellation_txid FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<i64>()
            .await?
            .is_some()
    );
    Ok(())
}

async fn assert_nsfe_resubmissions(app: &Application, admin: &User, draft: i64) {
    let identical = app
        .patch(format!("/erp/financeiro/faturamento/{draft}/nsfe"))
        .acting_as(admin)
        .json(json!({"nsfe_number":"NFS-45","nsfe_issued_on":"2027-06-02"}))
        .await;
    identical.assert_status(200);
    assert_eq!(identical.json(), json!({"unchanged":true}));
    let inertia_noop = app
        .patch(format!("/erp/financeiro/faturamento/{draft}/nsfe"))
        .acting_as(admin)
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .json(json!({"nsfe_number":"NFS-45","nsfe_issued_on":"2027-06-02"}))
        .await;
    inertia_noop.assert_ok().assert_inertia();
    app.patch(format!("/erp/financeiro/faturamento/{draft}/nsfe"))
        .acting_as(admin)
        .json(json!({"nsfe_number":"NFS-46","nsfe_issued_on":"2027-06-02"}))
        .await
        .assert_status(422);
}

async fn assert_nsfe_xml_is_encrypted_at_rest(firm_id: i64, draft: i64, xml: &[u8]) -> laravel::Result<()> {
    let encrypted = query!("SELECT nsfe_xml_encrypted FROM invoices WHERE firm_id={firm_id} AND id={draft}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_ne!(encrypted, std::str::from_utf8(xml).unwrap());
    assert_eq!(
        query!("SELECT nsfe_xml_encrypted FROM invoices WHERE firm_id={firm_id} AND id={draft}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap()
            .as_str(),
        std::str::from_utf8(xml).unwrap()
    );
    Ok(())
}

#[laravel::test]
async fn nsfe_xml_is_encrypted_downloadable_immutable_and_idempotent(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let (draft, _) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category(firm.id, "honorarios_contratuais").await?,
        "2027-06-01",
        "2027-06-01",
        20_000,
    )
    .await?;
    let xml = b"<?xml version=\"1.0\"?><NFS-e><Numero>45</Numero></NFS-e>";
    app.patch(format!("/erp/financeiro/faturamento/{draft}/nsfe"))
        .acting_as(&admin)
        .attach("nsfe_xml", Attachment::from_data(xml.to_vec(), "nfse.xml"))
        .form([("nsfe_number", "NFS-45"), ("nsfe_issued_on", "2027-06-02")])
        .await
        .assert_redirect();
    assert_nsfe_xml_is_encrypted_at_rest(firm.id, draft, xml).await?;
    app.get(format!("/erp/financeiro/faturamento/{draft}/nsfe.xml"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_header("content-type", "application/xml; charset=utf-8")
        .assert_header("cache-control", "private, no-store");
    assert_nsfe_resubmissions(&app, &admin, draft).await;
    assert!(
        query!("UPDATE invoices SET nsfe_number='NFS-46' WHERE firm_id={firm.id} AND id={draft}")
            .update()
            .await
            .is_err()
    );
    Ok(())
}

/// Ids of the two invoices (issued and cancelled) and their manual items rotated in the test.
#[derive(Clone, Copy)]
struct Rotation {
    firm_id: i64,
    draft: i64,
    item: i64,
    canceled: i64,
    canceled_item: i64,
}

async fn write_legacy_ciphertexts(r: &Rotation) -> laravel::Result<()> {
    let old_key = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?;
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_key_rotation','on',true)")
            .statement()
            .await?;
        write_legacy_issued_texts(tx, r, &old_key).await?;
        write_legacy_cancelled_texts(tx, r, &old_key).await
    })
    .await
}

async fn write_legacy_issued_texts(
    tx: &mut db::Transaction<'_>,
    r: &Rotation,
    old_key: &Encrypter,
) -> laravel::Result<()> {
    let Rotation {
        firm_id, draft, item, ..
    } = *r;
    let old_free_text = old_key.encrypt_string("Texto livre legado")?;
    let old_item_text = old_key.encrypt_string("Descrição manual legado")?;
    let old_service = old_key.encrypt_string("Descrição de serviço legada")?;
    tx.query("UPDATE invoices SET free_text_encrypted=$1,service_description=$2 WHERE firm_id=$3 AND id=$4")
        .bind(old_free_text)
        .bind(old_service)
        .bind(firm_id)
        .bind(draft)
        .update()
        .await?;
    tx.query("UPDATE invoice_items SET description=$1 WHERE firm_id=$2 AND id=$3")
        .bind(old_item_text)
        .bind(firm_id)
        .bind(item)
        .update()
        .await?;
    Ok(())
}

async fn write_legacy_cancelled_texts(
    tx: &mut db::Transaction<'_>,
    r: &Rotation,
    old_key: &Encrypter,
) -> laravel::Result<()> {
    let Rotation {
        firm_id,
        canceled,
        canceled_item,
        ..
    } = *r;
    let old_service = old_key.encrypt_string("Descrição de serviço legada")?;
    let old_canceled_text = old_key.encrypt_string("Texto cancelado legado")?;
    let old_canceled_item = old_key.encrypt_string("Descrição cancelada legada")?;
    let old_cancellation_reason = old_key.encrypt_string("Motivo de cancelamento legado")?;
    tx.query("UPDATE invoices SET service_description=$1,free_text_encrypted=$2 WHERE firm_id=$3 AND id=$4")
        .bind(old_service)
        .bind(old_canceled_text)
        .bind(firm_id)
        .bind(canceled)
        .update()
        .await?;
    tx.query("UPDATE invoices SET cancellation_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
        .bind(old_cancellation_reason)
        .bind(firm_id)
        .bind(canceled)
        .update()
        .await?;
    tx.query("UPDATE invoice_items SET description=$1 WHERE firm_id=$2 AND id=$3")
        .bind(old_canceled_item)
        .bind(firm_id)
        .bind(canceled_item)
        .update()
        .await?;
    Ok(())
}

async fn assert_issued_texts_rotated(r: &Rotation) -> laravel::Result<()> {
    let Rotation {
        firm_id, draft, item, ..
    } = *r;
    let free_text = query!("SELECT free_text_encrypted FROM invoices WHERE firm_id={firm_id} AND id={draft}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    let item_text = query!("SELECT description FROM invoice_items WHERE firm_id={firm_id} AND id={item}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    let issued_service_text = query!("SELECT service_description FROM invoices WHERE firm_id={firm_id} AND id={draft}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    assert!(!free_text.uses_previous_key());
    assert!(!item_text.uses_previous_key());
    assert!(!issued_service_text.uses_previous_key());
    assert_eq!(free_text.as_str(), "Texto livre legado");
    assert_eq!(item_text.as_str(), "Descrição manual legado");
    assert_eq!(issued_service_text.as_str(), "Descrição de serviço legada");
    Ok(())
}

async fn assert_cancelled_texts_rotated(r: &Rotation) -> laravel::Result<()> {
    let Rotation {
        firm_id,
        canceled,
        canceled_item,
        ..
    } = *r;
    let canceled_text = query!("SELECT free_text_encrypted FROM invoices WHERE firm_id={firm_id} AND id={canceled}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    let canceled_item_text =
        query!("SELECT description FROM invoice_items WHERE firm_id={firm_id} AND id={canceled_item}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    let service_text = query!("SELECT service_description FROM invoices WHERE firm_id={firm_id} AND id={canceled}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    let cancellation_reason =
        query!("SELECT cancellation_reason_encrypted FROM invoices WHERE firm_id={firm_id} AND id={canceled}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert!(!canceled_text.uses_previous_key());
    assert!(!canceled_item_text.uses_previous_key());
    assert!(!service_text.uses_previous_key());
    assert!(!cancellation_reason.uses_previous_key());
    assert_eq!(canceled_text.as_str(), "Texto cancelado legado");
    assert_eq!(canceled_item_text.as_str(), "Descrição cancelada legada");
    assert_eq!(service_text.as_str(), "Descrição de serviço legada");
    assert_eq!(cancellation_reason.as_str(), "Motivo de cancelamento legado");
    Ok(())
}

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

/// Draft + issued invoice with a manual item, and a second one issued and cancelled, with free text.
async fn seed_rotation_invoices(scene: &(Firm, User, Contact, LegalCase)) -> laravel::Result<Rotation> {
    let (firm, admin, client, case) = scene;
    let entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let draft = invoicing::create_draft(
        firm.id,
        client.id,
        &[entry],
        "2027-03-01",
        false,
        None,
        Some("Texto livre"),
        admin.id,
    )
    .await?;
    let item = invoicing::add_manual_item(firm.id, draft, "Descrição manual", "12,50", admin.id).await?;
    let category = category(firm.id, "honorarios_contratuais").await?;
    invoicing::emit(firm.id, draft, category, "2027-03-31", "2027-03-01", admin.id).await?;
    let second_entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let canceled = invoicing::create_draft(
        firm.id,
        client.id,
        &[second_entry],
        "2027-03-01",
        false,
        None,
        Some("Texto cancelado"),
        admin.id,
    )
    .await?;
    let canceled_item = invoicing::add_manual_item(firm.id, canceled, "Descrição cancelada", "12,50", admin.id).await?;
    invoicing::emit(firm.id, canceled, category, "2027-03-31", "2027-03-02", admin.id).await?;
    invoicing::cancel(firm.id, canceled, "rotacionar cancelada", admin.id).await?;
    Ok(Rotation {
        firm_id: firm.id,
        draft,
        item,
        canceled,
        canceled_item,
    })
}

#[laravel::test(app = app_with_previous_key)]
async fn draft_free_text_and_manual_item_descriptions_rotate_from_previous_key(
    app: Application,
) -> laravel::Result<()> {
    let rotation = seed_rotation_invoices(&setup().await?).await?;
    let Rotation {
        firm_id,
        draft,
        canceled,
        ..
    } = rotation;
    write_legacy_ciphertexts(&rotation).await?;
    app.command("sealed:rotate-keys").await.assert_successful();
    assert_issued_texts_rotated(&rotation).await?;
    assert_cancelled_texts_rotated(&rotation).await?;
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm_id} AND id={draft}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("emitida")
    );
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm_id} AND id={canceled}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelada")
    );
    Ok(())
}

#[laravel::test]
async fn client_pdf_needs_an_issued_invoice_of_the_firm_and_finance_access(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 35_000).await?;
    let draft = draft_with_internal_text(firm.id, admin.id, client.id, entry).await?;
    let path = format!("/erp/financeiro/faturamento/{draft}/cliente.pdf");
    app.get(&path).acting_as(&admin).await.assert_status(404);

    let category = category(firm.id, "honorarios_contratuais").await?;
    invoicing::emit(firm.id, draft, category, "2027-06-30", "2027-06-01", admin.id).await?;
    app.get(&path).acting_as(&admin).await.assert_status(503);
    let renderer = fake_renderer(&app);
    let response = app.get(&path).acting_as(&admin).await;
    response
        .assert_ok()
        .assert_header("content-type", "application/pdf")
        .assert_header("cache-control", "private, no-store")
        .assert_header("x-content-type-options", "nosniff")
        .assert_download(&format!("fatura-{draft}.pdf"));
    assert!(response.text().starts_with("%PDF-"));
    let pages = renderer.pages();
    assert_eq!(pages.len(), 1);
    assert!(pages[0].title.starts_with("Fatura 2027/"), "{}", pages[0].title);

    let outsider = user("colaborador").await?;
    app.get(&path).acting_as(&outsider).await.assert_status(403);
    app.get(&path).await.assert_redirect();
    Ok(())
}
