use app::config::filesystems::CASE_EXPENSE_RECEIPTS_DISK;
use app::jobs::SweepCollectionReminders;
use app::models::{Contact, Firm, LegalCase, User};
use app::seeders;
use app::services::{case_expenses, finance, invoicing, timesheets};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;
use sha2::Digest;

const OLD_KEY: &str = "0123456789abcdef0123456789abcdef";

async fn setup(app: &Application) -> laravel::Result<(Firm, User, Contact, LegalCase)> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let client = create!(Contact::factory() { firm_id: firm.id, contact_type: "client", status: "active", name: "Cliente Fatura" }).await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(client.id), responsible_user_id: Some(admin.id) }).await?;
    Ok((firm, admin, client, case))
}

async fn grant_finance_permission(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let permission_id = query!("SELECT id FROM permissions WHERE key={key}")
        .scalar::<i64>()
        .await?
        .unwrap();
    query!("INSERT INTO profile_permission (profile_id,permission_id) VALUES ({profile_id},{permission_id}) ON CONFLICT DO NOTHING")
        .insert().await?;
    Ok(())
}

async fn approved_entry(firm_id: i64, admin_id: i64, case_id: i64, amount_cents: i64) -> laravel::Result<i64> {
    approved_entry_with_snapshot(firm_id, admin_id, case_id, amount_cents, "associado_pleno", true).await
}

async fn approved_entry_with_snapshot(
    firm_id: i64,
    admin_id: i64,
    case_id: i64,
    rate_cents: i64,
    band_code: &str,
    billable: bool,
) -> laravel::Result<i64> {
    let member_id = query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={admin_id}")
        .scalar::<i64>()
        .await?
        .expect("seeded firm membership");
    let description = timesheets::encrypt_description("Nota interna não incluída na fatura")?;
    Ok(query!("INSERT INTO time_entries (firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
        VALUES ({firm_id},{member_id},{case_id},'2027-02-01',60,{description},{billable},'aprovado',{rate_cents},{band_code}) RETURNING id")
        .scalar::<i64>().await?.expect("time entry inserted"))
}

async fn reimbursable_expense(firm_id: i64, admin_id: i64, case_id: i64, amount_cents: i64) -> laravel::Result<i64> {
    let category_id = query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code='custas_adiantadas'")
        .scalar::<i64>()
        .await?
        .expect("seeded expense category");
    let member_id = query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={admin_id}")
        .scalar::<i64>()
        .await?
        .expect("seeded firm membership");
    case_expenses::create(
        firm_id,
        case_expenses::NewExpense {
            legal_case_id: case_id,
            incurred_on: "2027-02-10",
            amount_cents,
            category_id,
            description: "Custas do processo sigiloso",
            supplier: Some("Fornecedor confidencial"),
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-02-10"),
            payment_account_id: None,
            created_by: member_id,
            audit_user_id: admin_id,
        },
    )
    .await
}

async fn add_expense_receipt(firm_id: i64, expense_id: i64) -> laravel::Result<i64> {
    let bytes = b"%PDF-1.7\nfixture\n%%EOF";
    let token = query!("SELECT gen_random_uuid()::text")
        .scalar::<String>()
        .await?
        .unwrap();
    let storage_key = format!("case-expenses/{firm_id}/{expense_id}/{token}.enc");
    let data_key = Encrypter::generate_key(Cipher::Aes256Gcm);
    let encrypted = Encrypter::new(data_key.as_bytes(), Cipher::Aes256Gcm)?
        .encrypt(hex::encode(bytes))?
        .into_bytes();
    storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?
        .put(&storage_key, encrypted)
        .await?;
    let original_name = laravel::crypt::encrypt_string("recibo.pdf")?;
    let data_key_encrypted = laravel::crypt::encrypt_string(&data_key)?;
    let sha256 = hex::encode(sha2::Sha256::digest(bytes));
    let size = bytes.len() as i64;
    Ok(query!("INSERT INTO case_expense_receipts(firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted)
        VALUES({firm_id},{expense_id},{storage_key},{sha256},{size},'application/pdf',{original_name},{data_key_encrypted}) RETURNING id")
        .insert_returning_id().await?.unwrap())
}

async fn bank_account(firm_id: i64, admin_id: i64) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta para teste de reembolso",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-01-01",
            audit_user_id: admin_id,
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn issue_invoice(
    firm_id: i64,
    admin_id: i64,
    client_id: i64,
    case_id: i64,
    category_id: i64,
    competence_month: &str,
    issued_on: &str,
    amount_cents: i64,
) -> laravel::Result<(i64, String)> {
    let entry = approved_entry(firm_id, admin_id, case_id, amount_cents).await?;
    let draft = invoicing::create_draft(
        firm_id,
        client_id,
        &[entry],
        competence_month,
        false,
        None,
        None,
        admin_id,
    )
    .await?;
    let due_on = format!("{}-12-31", issued_on.get(0..4).unwrap_or("2027"));
    let number = invoicing::emit(firm_id, draft, category_id, &due_on, issued_on, admin_id).await?;
    Ok((draft, number))
}

#[test]
fn withholding_uses_integer_rounding_and_the_month_threshold() {
    let calc = |gross, prior| {
        invoicing::calculate_withholding(gross, prior, 0, "sociedade", "lucro_presumido", true, 0, false)
    };
    let ten_thousand = calc(1_000_000, 0);
    assert_eq!((ten_thousand.irrf_cents, ten_thousand.csrf_cents), (15_000, 46_500));
    assert_eq!(1_000_000 - ten_thousand.irrf_cents - ten_thousand.csrf_cents, 938_500);
    let five_hundred = calc(50_000, 0);
    assert_eq!((five_hundred.irrf_cents, five_hundred.csrf_cents), (0, 2_325));
    assert_eq!(50_000 - five_hundred.irrf_cents - five_hundred.csrf_cents, 47_675);
    let two_hundred = calc(20_000, 0);
    assert_eq!((two_hundred.irrf_cents, two_hundred.csrf_cents), (0, 0));
    assert_eq!(20_000 - two_hundred.irrf_cents - two_hundred.csrf_cents, 20_000);
    let first_month_invoice = calc(15_000, 0);
    assert_eq!(
        (
            first_month_invoice.csrf_cumulative_cents,
            first_month_invoice.csrf_cents
        ),
        (698, 0)
    );
    let second_month_invoice =
        invoicing::calculate_withholding(15_000, 15_000, 0, "sociedade", "lucro_presumido", true, 0, false);
    assert_eq!(
        (
            second_month_invoice.csrf_cumulative_cents,
            second_month_invoice.csrf_cents
        ),
        (1_395, 1_395)
    );
    assert_eq!(
        invoicing::calculate_withholding(1_000_000, 0, 0, "sociedade", "simples_nacional", true, 500, false).iss_cents,
        0
    );
    assert_eq!(
        invoicing::calculate_withholding(1_000_000, 0, 0, "sociedade", "lucro_real", false, 500, false).irrf_cents,
        0
    );
    let autonomous = invoicing::calculate_withholding(1_000_000, 0, 0, "autonomo_pf", "lucro_real", true, 500, false);
    assert_eq!(
        (autonomous.irrf_cents, autonomous.csrf_cents, autonomous.iss_cents),
        (0, 0, 0)
    );
    assert_eq!(
        invoicing::calculate_withholding(1_000_000, 0, 0, "sociedade", "lucro_real", true, 500, true).iss_cents,
        0
    );
    assert_eq!(
        invoicing::calculate_withholding(1_000_000, 0, 0, "sociedade", "lucro_real", true, 500, false).iss_cents,
        50_000
    );
}

#[laravel::test]
async fn draft_reservation_deletion_emission_and_cancellation_preserve_the_invoice_number(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    query!("UPDATE contacts SET is_company=true WHERE firm_id={firm.id} AND id={client.id}")
        .update()
        .await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm.id}")
        .update()
        .await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 1_000_000).await?;
    let first =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-02-01", false, None, None, admin.id).await?;
    let reserved = query!("SELECT invoice_id FROM time_entries WHERE firm_id={firm.id} AND id={entry}")
        .scalar::<i64>()
        .await?;
    assert_eq!(reserved, Some(first));
    assert!(
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-02-01", false, None, None, admin.id)
            .await
            .is_err()
    );
    invoicing::delete_draft(firm.id, first, admin.id).await?;
    assert_eq!(
        query!("SELECT invoice_id FROM time_entries WHERE firm_id={firm.id} AND id={entry}")
            .scalar::<Option<i64>>()
            .await?
            .flatten(),
        None
    );
    let draft = invoicing::create_draft(
        firm.id,
        client.id,
        &[entry],
        "2027-02-01",
        false,
        Some(true),
        Some("Observação adicional"),
        admin.id,
    )
    .await?;
    let additional_entry = approved_entry(firm.id, admin.id, case.id, 20_000).await?;
    invoicing::add_time_entry(firm.id, draft, additional_entry, admin.id).await?;
    let additional_item = query!("SELECT id FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft} AND time_entry_id={additional_entry}")
        .scalar::<i64>().await?.expect("additional time item");
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={draft} AND action='finance.invoice.item_added'")
            .scalar::<serde_json::Value>().await?.unwrap(),
        json!({"kind":"tempo","item_id":additional_item})
    );
    assert_eq!(invoicing::draft_items(firm.id, draft).await?.len(), 2);
    invoicing::remove_draft_item(firm.id, draft, additional_item, admin.id).await?;
    assert_eq!(
        query!("SELECT invoice_id FROM time_entries WHERE firm_id={firm.id} AND id={additional_entry}")
            .scalar::<Option<i64>>()
            .await?
            .flatten(),
        None
    );
    let manual_item = invoicing::add_manual_item(firm.id, draft, "Custas judiciais", "50,00", admin.id).await?;
    assert!(
        invoicing::invoices(firm.id)
            .await?
            .iter()
            .any(|invoice| invoice.id == draft && invoice.has_free_text)
    );
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={draft} AND action='finance.invoice.item_added' ORDER BY id DESC LIMIT 1")
            .scalar::<serde_json::Value>().await?.unwrap(),
        json!({"kind":"manual","item_id":manual_item})
    );
    let manual_cipher = query!("SELECT description FROM invoice_items WHERE firm_id={firm.id} AND id={manual_item}")
        .scalar::<Encrypted<String>>()
        .await?
        .expect("manual item encryption");
    assert_eq!(manual_cipher.as_str(), "Custas judiciais");
    assert_eq!(
        invoicing::draft_items(firm.id, draft).await?[0].description,
        "Serviços advocatícios"
    );
    invoicing::remove_draft_item(firm.id, draft, manual_item, admin.id).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let number = invoicing::emit(firm.id, draft, category, "2027-02-28", "2027-02-01", admin.id).await?;
    assert_eq!(number, "2027/000001");
    let invoices_page = app
        .get("/erp/financeiro/faturamento")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert!(
        invoices_page
            .prop("invoices")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|invoice| invoice["id"].as_i64() == Some(draft) && invoice["has_free_text"] == true)
    );
    let invoice = query!(
        "SELECT gross_cents,irrf_cents,csrf_cents,net_cents FROM invoices WHERE firm_id={firm.id} AND id={draft}"
    )
    .select_one_as::<(i64, i64, i64, i64)>()
    .await?
    .unwrap();
    assert_eq!(invoice, (1_000_000, 15_000, 46_500, 938_500));
    let description = query!("SELECT service_description FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    assert_eq!(
        description.as_str(),
        "Honorários advocatícios — Fatura nº 2027/000001 — Ref. 02/2027"
    );
    let free_text = query!("SELECT free_text_encrypted FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    assert_eq!(free_text.as_str(), "Observação adicional");
    let classification = query!("SELECT subject_type,metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={client.id} AND action='finance.invoice.client_classified'")
        .select_one_as::<(String,serde_json::Value)>().await?.unwrap();
    assert_eq!(classification.0, "Contact");
    assert_eq!(classification.1, json!({"kind":"company_type"}));
    let cipher = query!("SELECT free_text_encrypted FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!cipher.contains("Observação adicional"));
    let item_description =
        query!("SELECT description FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert_eq!(item_description.as_str(), "Serviços advocatícios");
    let title =
        query!("SELECT t.amount_cents FROM finance_titles t WHERE t.firm_id={firm.id} AND t.document_number={number}")
            .scalar::<i64>()
            .await?;
    assert_eq!(title, Some(938_500));
    let invoice_title_id = title_id_for_number(firm.id, &number).await?;
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.title.created' AND subject_id={invoice_title_id}")
            .scalar::<serde_json::Value>()
            .await?
            .unwrap(),
        json!({"kind":"receber"})
    );
    assert_eq!(
        query!("SELECT status FROM time_entries WHERE firm_id={firm.id} AND id={entry}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("faturado")
    );
    assert!(
        query!("UPDATE invoices SET gross_cents=gross_cents+1 WHERE firm_id={firm.id} AND id={draft}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("UPDATE invoice_items SET amount_cents=amount_cents+1 WHERE firm_id={firm.id} AND invoice_id={draft}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("UPDATE time_entries SET minutes=minutes+1 WHERE firm_id={firm.id} AND id={entry}")
            .update()
            .await
            .is_err()
    );
    let unbill_outside_cancellation = db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_cancel','on',true)")
            .statement()
            .await?;
        tx.query("UPDATE time_entries SET status='aprovado',invoice_id=NULL WHERE firm_id=$1 AND id=$2")
            .bind(firm.id)
            .bind(entry)
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(
        unbill_outside_cancellation.is_err(),
        "unbilling must fail outside the cancellation transaction"
    );
    query!(
        "UPDATE invoices SET nsfe_number='NFS-45',nsfe_issued_on='2027-02-20' WHERE firm_id={firm.id} AND id={draft}"
    )
    .update()
    .await?;
    let title_id = title_id_for_number(firm.id, &number).await?;
    let abuse = db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_cancel','on',true)")
            .statement()
            .await?;
        finance::cancel_title_in_transaction(tx, firm.id, title_id, "tentativa de abuso", admin.id).await?;
        let reason = tx
            .query("SELECT cancellation_reason_encrypted FROM finance_titles WHERE firm_id=$1 AND id=$2")
            .bind(firm.id)
            .bind(title_id)
            .scalar::<Encrypted<String>>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        tx.query("UPDATE invoices SET status='cancelada',cancellation_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(reason)
            .bind(firm.id)
            .bind(draft)
            .update()
            .await?;
        tx.query("UPDATE invoice_items SET reservation_active=false WHERE firm_id=$1 AND invoice_id=$2")
            .bind(firm.id)
            .bind(draft)
            .update()
            .await?;
        tx.query(
            "UPDATE time_entries SET status='aprovado',invoice_id=NULL,minutes=minutes+1 WHERE firm_id=$1 AND id=$2",
        )
        .bind(firm.id)
        .bind(entry)
        .update()
        .await?;
        Ok(())
    })
    .await;
    assert!(
        abuse.is_err(),
        "the cancellation exception must not permit minute changes"
    );
    let rate_abuse = db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_cancel','on',true)").statement().await?;
        finance::cancel_title_in_transaction(tx, firm.id, title_id, "tentativa de abuso", admin.id).await?;
        let reason = tx.query("SELECT cancellation_reason_encrypted FROM finance_titles WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(title_id).scalar::<Encrypted<String>>().await?.ok_or_else(||laravel::abort(500))?;
        tx.query("UPDATE invoices SET status='cancelada',cancellation_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(reason).bind(firm.id).bind(draft).update().await?;
        tx.query("UPDATE invoice_items SET reservation_active=false WHERE firm_id=$1 AND invoice_id=$2")
            .bind(firm.id).bind(draft).update().await?;
        tx.query("UPDATE time_entries SET status='aprovado',invoice_id=NULL,rate_cents_snapshot=rate_cents_snapshot+1 WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(entry).update().await?;
        Ok(())
    }).await;
    assert!(
        rate_abuse.is_err(),
        "the cancellation exception must not permit rate changes"
    );
    invoicing::cancel(firm.id, draft, "Cancelamento de teste", admin.id).await?;
    assert_eq!(
        query!("SELECT status FROM time_entries WHERE firm_id={firm.id} AND id={entry}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aprovado")
    );
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelada")
    );
    let cancel_metadata = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={draft} AND action='finance.invoice.cancelled'")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(cancel_metadata, json!({"kind":"invoice"}));
    let draft_metadata = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={draft} AND action='finance.invoice.draft_created'")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(draft_metadata, json!({"kind":"invoice"}));
    let next = invoicing::create_draft(firm.id, client.id, &[entry], "2027-02-01", false, None, None, admin.id).await?;
    assert_eq!(
        invoicing::emit(firm.id, next, category, "2027-02-28", "2027-02-01", admin.id).await?,
        "2027/000002"
    );
    let audits=query!("SELECT action,metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={draft} AND action='finance.invoice.issued'")
        .select_one_as::<(String,serde_json::Value)>().await?.unwrap();
    assert_eq!(audits.0, "finance.invoice.issued");
    assert_eq!(
        audits.1,
        json!({"kind":"invoice","title_id":title_id_for_number(firm.id,&number).await?})
    );
    Ok(())
}

#[laravel::test]
async fn invoice_routes_accept_select_strings_and_blank_optional_text(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let first_entry = approved_entry(firm.id, admin.id, case.id, 50_000).await?;
    let second_entry = approved_entry(firm.id, admin.id, case.id, 20_000).await?;
    app.post("/erp/financeiro/faturamento")
        .acting_as(&admin)
        .json(json!({"client_id":client.id,"time_entry_ids":[first_entry],"competence_month":"2027-05-01","free_text":""}))
        .await
        .assert_redirect();
    let draft = query!(
        "SELECT id FROM invoices WHERE firm_id={firm.id} AND client_contact_id={client.id} AND status='rascunho'"
    )
    .scalar::<i64>()
    .await?
    .expect("draft created through the UI route");
    assert_eq!(
        query!("SELECT free_text_encrypted FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<Option<String>>()
            .await?
            .flatten(),
        None
    );
    app.post(format!("/erp/financeiro/faturamento/{draft}/itens/tempo"))
        .acting_as(&admin)
        .json(json!({"time_entry_id":second_entry.to_string()}))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT count(*)::bigint FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    app.post(format!("/erp/financeiro/faturamento/{draft}/emissao"))
        .acting_as(&admin)
        .json(json!({"category_id":category.to_string(),"issued_on":"2027-05-01","due_on":"2027-05-31"}))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("emitida")
    );
    app.patch(format!("/erp/financeiro/faturamento/{draft}/nsfe"))
        .acting_as(&admin)
        .json(json!({"nsfe_number":"NFS-45-UI","nsfe_issued_on":"2027-05-10"}))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT nsfe_number,nsfe_issued_on::text FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .select_one_as::<(Option<String>, Option<String>)>()
            .await?
            .unwrap(),
        (Some("NFS-45-UI".to_owned()), Some("2027-05-10".to_owned()))
    );
    Ok(())
}

#[laravel::test]
async fn client_view_exposes_nonblocking_simples_public_payer_and_rpa_notices(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    query!("UPDATE contacts SET is_company=true WHERE firm_id={firm.id} AND id={client.id}")
        .update()
        .await?;
    query!("UPDATE firms SET tax_regime='simples_nacional' WHERE id={firm.id}")
        .update()
        .await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let draft = invoicing::create_draft(firm.id, client.id, &[entry], "2027-06-01", true, None, None, admin.id).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    invoicing::emit(firm.id, draft, category, "2027-06-30", "2027-06-01", admin.id).await?;
    let simples_view = app
        .get(format!("/erp/financeiro/faturamento/{draft}/cliente"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(simples_view.prop("invoice.status").unwrap(), "emitida");
    assert_eq!(simples_view.prop("invoice.public_body_payer").unwrap(), true);
    assert_eq!(simples_view.prop("invoice.simples_nacional").unwrap(), true);
    assert!(simples_view.prop("invoice.nsfe_number").unwrap().is_null());
    assert_eq!(simples_view.prop("invoice.irrf_cents").unwrap(), "0");
    assert_eq!(simples_view.prop("invoice.csrf_cents").unwrap(), "0");

    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}")
        .update()
        .await?;
    let second_entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let rpa_draft = invoicing::create_draft(
        firm.id,
        client.id,
        &[second_entry],
        "2027-06-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    invoicing::emit(firm.id, rpa_draft, category, "2027-06-30", "2027-06-02", admin.id).await?;
    let rpa_view = app
        .get(format!("/erp/financeiro/faturamento/{rpa_draft}/cliente"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(rpa_view.prop("invoice.autonomous").unwrap(), true);
    assert_eq!(rpa_view.prop("invoice.status").unwrap(), "emitida");
    assert_eq!(rpa_view.prop("invoice.irrf_cents").unwrap(), "0");
    assert_eq!(rpa_view.prop("invoice.csrf_cents").unwrap(), "0");
    Ok(())
}

#[laravel::test]
async fn concurrent_emissions_receive_gapless_firm_year_numbers(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let first_entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let second_entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let first = invoicing::create_draft(
        firm.id,
        client.id,
        &[first_entry],
        "2027-03-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let second = invoicing::create_draft(
        firm.id,
        client.id,
        &[second_entry],
        "2027-03-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let (first_result, second_result) = tokio::join!(
        invoicing::emit(firm.id, first, category, "2027-03-31", "2027-03-01", admin.id),
        invoicing::emit(firm.id, second, category, "2027-03-31", "2027-03-01", admin.id),
    );
    let mut numbers = [first_result?, second_result?];
    numbers.sort();
    assert_eq!(numbers, ["2027/000001", "2027/000002"]);
    Ok(())
}

#[laravel::test]
async fn csrf_waiver_accumulates_across_emitted_invoices_in_the_same_month(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    query!("UPDATE contacts SET is_company=true WHERE firm_id={firm.id} AND id={client.id}")
        .update()
        .await?;
    query!("UPDATE firms SET tax_regime='lucro_real' WHERE id={firm.id}")
        .update()
        .await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let mut invoice_ids = Vec::new();
    for _ in 0..2 {
        let entry = approved_entry(firm.id, admin.id, case.id, 15_000).await?;
        let draft =
            invoicing::create_draft(firm.id, client.id, &[entry], "2027-03-01", false, None, None, admin.id).await?;
        invoicing::emit(firm.id, draft, category, "2027-03-31", "2027-03-01", admin.id).await?;
        invoice_ids.push(draft);
    }
    let first_invoice = invoice_ids[0];
    let second_invoice = invoice_ids[1];
    let taxes = query!("SELECT csrf_cumulative_cents,csrf_cents,irrf_cents,net_cents FROM invoices WHERE firm_id={firm.id} AND id={first_invoice}")
        .select_one_as::<(i64,i64,i64,i64)>().await?.unwrap();
    assert_eq!(taxes, (698, 0, 0, 15_000));
    let taxes = query!("SELECT csrf_cumulative_cents,csrf_cents,irrf_cents,net_cents FROM invoices WHERE firm_id={firm.id} AND id={second_invoice}")
        .select_one_as::<(i64,i64,i64,i64)>().await?.unwrap();
    assert_eq!(taxes, (1_395, 1_395, 0, 13_605));
    Ok(())
}

#[laravel::test]
async fn invoices_with_active_settlements_cannot_be_cancelled(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 50_000).await?;
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-03-01", false, None, None, admin.id).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let number = invoicing::emit(firm.id, draft, category, "2027-03-31", "2027-03-01", admin.id).await?;
    let title_id = title_id_for_number(firm.id, &number).await?;
    let account_id = finance::create_account(
        firm.id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta de teste",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-03-01",
            audit_user_id: admin.id,
        },
    )
    .await?;
    let membership_id = query!("SELECT id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 50_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-15",
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert!(
        invoicing::cancel(firm.id, draft, "Há baixa ativa", admin.id)
            .await
            .is_err()
    );
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("emitida")
    );
    assert_eq!(
        query!("SELECT status FROM time_entries WHERE firm_id={firm.id} AND id={entry}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("faturado")
    );
    Ok(())
}

#[laravel::test]
async fn invoice_csv_escapes_formula_prefixes_in_client_names(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, case) = setup(&app).await?;
    let client =
        create!(Contact::factory() { firm_id: firm.id, contact_type: "client", status: "active", name: "=1+1" })
            .await?;
    query!("UPDATE legal_cases SET contact_id={client.id} WHERE firm_id={firm.id} AND id={case.id}")
        .update()
        .await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 50_000).await?;
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-06-01", false, None, None, admin.id).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    invoicing::emit(firm.id, draft, category, "2027-06-30", "2027-06-01", admin.id).await?;
    let response = app.get("/erp/financeiro/faturamento.csv").acting_as(&admin).await;
    response.assert_ok().assert_download("faturas.csv");
    assert!(response.text().contains("\"'=1+1\""));
    Ok(())
}

#[laravel::test]
async fn queue_includes_only_approved_billable_entries_linked_to_client_cases(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let valid_for_client = approved_entry(firm.id, admin.id, case.id, 30_000).await?;
    let non_billable =
        approved_entry_with_snapshot(firm.id, admin.id, case.id, 35_000, "associado_senior", false).await?;
    let other_client = create!(Contact::factory() { firm_id: firm.id, contact_type: "client", status: "active", name: "Outro cliente" }).await?;
    let other_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(other_client.id), responsible_user_id: Some(admin.id) }).await?;
    let valid_for_other_client = approved_entry(firm.id, admin.id, other_case.id, 40_000).await?;
    let membership_id = query!("SELECT id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let draft_description = timesheets::encrypt_description("Ainda não aprovada")?;
    let draft = query!(
        "INSERT INTO time_entries (firm_id,membership_id,legal_case_id,worked_on,minutes,description,status)
        VALUES ({firm.id},{membership_id},{case.id},'2027-02-01',30,{draft_description},'rascunho') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let queue = invoicing::queue(firm.id).await?;
    let ids = queue.iter().map(|row| row.time_entry_id).collect::<Vec<_>>();
    assert_eq!(ids, vec![valid_for_client, valid_for_other_client]);
    assert!(!ids.contains(&non_billable));
    assert!(!ids.contains(&draft));
    assert_eq!(
        queue
            .iter()
            .find(|row| row.time_entry_id == valid_for_client)
            .unwrap()
            .client_id,
        client.id
    );
    assert_eq!(
        queue
            .iter()
            .find(|row| row.time_entry_id == valid_for_other_client)
            .unwrap()
            .client_id,
        other_client.id
    );
    Ok(())
}

#[laravel::test]
async fn inaccessible_sealed_queue_entries_are_aggregated_as_restricted(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    grant_finance_permission(firm.id, collaborator.id, "finance.view").await?;
    grant_finance_permission(firm.id, collaborator.id, "finance.manage").await?;
    let mut sealed_case = LegalCase::find_or_fail(case.id).await?;
    sealed_case.seal(admin.id).await?;
    let entry = approved_entry(firm.id, admin.id, sealed_case.id, 32_500).await?;
    let response = app
        .get("/erp/financeiro/faturamento")
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(response.prop("queue").unwrap().as_array().unwrap().len(), 0);
    let restricted = response.prop("restricted.0").unwrap();
    assert_eq!(restricted["client_id"], client.id);
    assert_eq!(restricted["client_name"], client.name);
    assert_eq!(restricted["case_label"], "Processo restrito");
    assert_eq!(restricted["count"], 1);
    assert_eq!(restricted["amount_cents"], "32500");
    assert!(restricted.get("legal_case_id").is_none());
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-03-01", false, None, None, admin.id).await?;
    invoicing::emit(firm.id, draft, category, "2027-03-31", "2027-03-01", admin.id).await?;
    let client_view = app
        .get(format!("/erp/financeiro/faturamento/{draft}/cliente"))
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(client_view.prop("items.0.case_label").unwrap(), "Processo restrito");
    assert!(client_view.prop("items.0.minutes").unwrap().is_null());
    assert!(client_view.prop("items.0.amount_cents").unwrap().is_null());
    assert!(client_view.prop("items.0.member_name").is_none());
    Ok(())
}

#[laravel::test]
async fn finance_authorization_hides_routes_and_limits_mutations_to_managers_and_admins(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let supervised = User::query()
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    app.get("/erp/financeiro/faturamento")
        .acting_as(&collaborator)
        .await
        .assert_status(403);
    grant_finance_permission(firm.id, supervised.id, "finance.view").await?;
    app.get("/erp/financeiro/faturamento")
        .acting_as(&supervised)
        .await
        .assert_ok()
        .assert_inertia();
    let entry = approved_entry(firm.id, admin.id, case.id, 50_000).await?;
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-03-01", false, None, None, admin.id).await?;
    app.post("/erp/financeiro/faturamento")
        .acting_as(&supervised)
        .json(json!({"client_id":client.id,"time_entry_ids":[entry],"competence_month":"2027-03-01"}))
        .await
        .assert_status(403);
    grant_finance_permission(firm.id, supervised.id, "finance.manage").await?;
    app.post(format!("/erp/financeiro/faturamento/{draft}/itens/manuais"))
        .acting_as(&supervised)
        .json(json!({"description":"Item administrativo","amount_brl":"10,00"}))
        .await
        .assert_status(403);
    Ok(())
}

#[laravel::test]
async fn iss_settings_store_basis_points_and_audit_only_the_setting_kind(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup(&app).await?;
    app.patch("/erp/financeiro/faturamento/configuracoes")
        .acting_as(&admin)
        .json(json!({"iss_retention_percent":"5.25","iss_fixo":true}))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT iss_retention_bps,iss_fixo FROM firms WHERE id={firm.id}")
            .select_one_as::<(i32, bool)>()
            .await?
            .unwrap(),
        (525, true)
    );
    assert_eq!(
        query!("SELECT subject_type,metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.invoice.iss_settings_updated'")
            .select_one_as::<(String,serde_json::Value)>().await?.unwrap(),
        ("Firm".to_owned(),json!({"kind":"iss_retention"}))
    );
    app.patch("/erp/financeiro/faturamento/configuracoes")
        .acting_as(&admin)
        .json(json!({"iss_retention_percent":"100.01","iss_fixo":false}))
        .await
        .assert_status(422);
    Ok(())
}

#[laravel::test]
async fn cross_firm_contact_entry_invoice_item_and_category_ids_are_not_resolvable(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let other_firm = Firm::factory().create().await?;
    let other_client = create!(Contact::factory() { firm_id: other_firm.id, contact_type: "client", status: "active", name: "Cliente externo" }).await?;
    let other_case = create!(LegalCase::factory() { firm_id: other_firm.id, contact_id: Some(other_client.id), responsible_user_id: Some(admin.id) }).await?;
    query!("INSERT INTO firm_user (firm_id,user_id,profile_id,active) SELECT {other_firm.id},{admin.id},id,true FROM profiles WHERE name='Administrator'")
        .insert().await?;
    let foreign_entry = approved_entry(other_firm.id, admin.id, other_case.id, 50_000).await?;
    let foreign_draft = invoicing::create_draft(
        other_firm.id,
        other_client.id,
        &[foreign_entry],
        "2027-03-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let foreign_item =
        query!("SELECT id FROM invoice_items WHERE firm_id={other_firm.id} AND invoice_id={foreign_draft}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let foreign_category =
        query!("SELECT id FROM finance_categories WHERE firm_id={other_firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let local_entry = approved_entry(firm.id, admin.id, case.id, 50_000).await?;
    let local_draft = invoicing::create_draft(
        firm.id,
        client.id,
        &[local_entry],
        "2027-03-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;

    app.post("/erp/financeiro/faturamento")
        .acting_as(&admin)
        .json(json!({"client_id":other_client.id,"time_entry_ids":[],"competence_month":"bad"}))
        .await
        .assert_status(404);
    app.post("/erp/financeiro/faturamento")
        .acting_as(&admin)
        .json(json!({"client_id":client.id,"time_entry_ids":[foreign_entry],"competence_month":"not-a-month"}))
        .await
        .assert_status(404);
    app.delete(format!("/erp/financeiro/faturamento/{foreign_draft}"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.delete(format!(
        "/erp/financeiro/faturamento/{local_draft}/itens/{foreign_item}"
    ))
    .acting_as(&admin)
    .await
    .assert_status(404);
    app.post(format!("/erp/financeiro/faturamento/{local_draft}/emissao"))
        .acting_as(&admin)
        .json(json!({"category_id":foreign_category,"due_on":"invalid-date","issued_on":"2027-03-01"}))
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test]
async fn client_invoice_view_uses_snapshotted_masking_and_band_subtotals(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let mut sealed_case = LegalCase::find_or_fail(case.id).await?;
    sealed_case.seal(admin.id).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    query!("INSERT INTO case_billing_configs (firm_id,legal_case_id,billing_mode,mask_rates) VALUES ({firm.id},{case.id},'por_hora',false)")
        .insert().await?;
    let unmasked_entry = approved_entry(firm.id, admin.id, case.id, 35_000).await?;
    let unmasked_draft = invoicing::create_draft(
        firm.id,
        client.id,
        &[unmasked_entry],
        "2027-04-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let manual_id =
        invoicing::add_manual_item(firm.id, unmasked_draft, "Consultoria contratual", "10,00", admin.id).await?;
    let unmasked_number =
        invoicing::emit(firm.id, unmasked_draft, category, "2027-04-30", "2027-04-01", admin.id).await?;
    let unmasked_view = app
        .get(format!("/erp/financeiro/faturamento/{unmasked_draft}/cliente"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(
        unmasked_view.prop("invoice.description").unwrap().as_str().unwrap(),
        format!("Honorários advocatícios — Fatura nº {unmasked_number} — Ref. 04/2027")
    );
    assert_eq!(unmasked_view.prop("items.0.member_name").unwrap(), "Administrador Demo");
    assert_eq!(unmasked_view.prop("items.0.amount_cents").unwrap(), "35000");
    assert_eq!(
        unmasked_view.prop("items.1.description").unwrap(),
        "Consultoria contratual"
    );
    assert_eq!(unmasked_view.prop("items.1.amount_cents").unwrap(), "1000");

    query!("UPDATE case_billing_configs SET mask_rates=true WHERE firm_id={firm.id} AND legal_case_id={case.id}")
        .update()
        .await?;
    let first_rate = approved_entry_with_snapshot(firm.id, admin.id, case.id, 35_000, "associado_pleno", true).await?;
    let second_rate = approved_entry_with_snapshot(firm.id, admin.id, case.id, 50_000, "socio", true).await?;
    let masked_hourly_draft = invoicing::create_draft(
        firm.id,
        client.id,
        &[first_rate, second_rate],
        "2027-04-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let masked_number = invoicing::emit(
        firm.id,
        masked_hourly_draft,
        category,
        "2027-04-30",
        "2027-04-02",
        admin.id,
    )
    .await?;
    query!("UPDATE case_billing_configs SET mask_rates=false WHERE firm_id={firm.id} AND legal_case_id={case.id}")
        .update()
        .await?;
    let masked_hourly = app
        .get(format!("/erp/financeiro/faturamento/{masked_hourly_draft}/cliente"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(
        masked_hourly.prop("invoice.description").unwrap().as_str().unwrap(),
        format!("Honorários advocatícios — Fatura nº {masked_number} — Ref. 04/2027")
    );
    let subtotals = masked_hourly.prop("items").unwrap().as_array().unwrap();
    assert_eq!(subtotals.len(), 2);
    assert!(subtotals.iter().all(|item| {
        item["kind"] == "subtotal"
            && item
                .as_object()
                .is_some_and(|fields| !fields.contains_key("member_name"))
            && item["amount_cents"].is_string()
    }));

    query!("UPDATE case_billing_configs SET mask_rates=true WHERE firm_id={firm.id} AND legal_case_id={case.id}")
        .update()
        .await?;
    let single_rate = approved_entry(firm.id, admin.id, case.id, 35_000).await?;
    let single_draft = invoicing::create_draft(
        firm.id,
        client.id,
        &[single_rate],
        "2027-04-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    invoicing::emit(firm.id, single_draft, category, "2027-04-30", "2027-04-03", admin.id).await?;
    let single_view = app
        .get(format!("/erp/financeiro/faturamento/{single_draft}/cliente"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert!(single_view.prop("items.0.amount_cents").unwrap().is_null());
    assert!(single_view.prop("items.0.member_name").is_none());

    for (index, mode) in ["fixo", "mensal", "blended"].into_iter().enumerate() {
        let blended_rate: Option<i64> = (mode == "blended").then_some(25_000);
        query!("UPDATE case_billing_configs SET billing_mode={mode},blended_rate_cents={blended_rate},mask_rates=true WHERE firm_id={firm.id} AND legal_case_id={case.id}")
            .update().await?;
        let entry = approved_entry(firm.id, admin.id, case.id, 35_000).await?;
        let draft =
            invoicing::create_draft(firm.id, client.id, &[entry], "2027-04-01", false, None, None, admin.id).await?;
        let issue_day = format!("2027-04-0{}", index + 4);
        invoicing::emit(firm.id, draft, category, "2027-04-30", &issue_day, admin.id).await?;
        let masked_view = app
            .get(format!("/erp/financeiro/faturamento/{draft}/cliente"))
            .acting_as(&admin)
            .await
            .assert_ok()
            .assert_inertia();
        assert!(masked_view.prop("items.0.amount_cents").unwrap().is_null());
        assert!(masked_view.prop("items.0.member_name").is_none());
        assert_eq!(masked_view.prop("items.0.minutes").unwrap(), 60);
    }
    assert!(
        query!("SELECT id FROM invoice_items WHERE firm_id={firm.id} AND id={manual_id}")
            .scalar::<i64>()
            .await?
            .is_some()
    );
    Ok(())
}

#[laravel::test]
async fn issued_invoice_receivable_gets_collection_defaults_and_safe_reminder_content(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let (_, invoice_number) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-01-01",
        "2027-01-15",
        100_000,
    )
    .await?;
    let title_id = title_id_for_number(firm.id, &invoice_number).await?;

    assert_eq!(
        query!(
            "SELECT multa_bps,encargos_mode FROM finance_title_charges WHERE firm_id={firm.id} AND title_id={title_id}"
        )
        .select_one_as::<(i32, String)>()
        .await?,
        Some((0, "legal".into()))
    );
    assert_eq!(
        query!("SELECT count(*) FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id} AND active AND status='agendada' AND channel='email'")
            .scalar::<i64>()
            .await?
            .unwrap(),
        5
    );

    app.travel_to("2028-01-05T15:00:00Z".parse::<Timestamp>()?);
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let messages = query!("SELECT subject,body FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id}")
        .select_as::<(String, String)>()
        .await?;
    assert!(!messages.is_empty());
    for (subject, body) in messages {
        assert!(subject.contains(&format!("Título nº {title_id}")));
        assert!(body.contains(&format!("Título nº {title_id}")));
        assert!(!subject.contains(&invoice_number));
        assert!(!body.contains(&invoice_number));
    }
    Ok(())
}

#[laravel::test]
async fn invoice_title_foreign_key_survives_document_collision_and_reversal(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let member_id = query!("SELECT id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let manual_title = finance::create_titles(
        firm.id,
        finance::NewTitle {
            kind: "receber",
            category_id: category,
            default_account_id: None,
            contact_id: Some(client.id),
            legal_case_id: None,
            description: "Título manual",
            document_number: Some("2027/000001"),
            issued_on: "2027-01-01",
            due_on: "2027-02-01",
            competence_month: "2027-01-01",
            amount_cents: 5_000,
            installments: 1,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?[0];
    let entry = approved_entry(firm.id, admin.id, case.id, 50_000).await?;
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-01-01", false, None, None, admin.id).await?;
    let number = invoicing::emit(firm.id, draft, category, "2027-01-31", "2027-01-01", admin.id).await?;
    assert_eq!(number, "2027/000001");
    let invoice_title = query!("SELECT receivable_title_id FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert_ne!(invoice_title, manual_title);
    assert_eq!(
        finance::cancel_title(firm.id, invoice_title, "cancele pela fatura", admin.id)
            .await
            .unwrap_err()
            .status(),
        422
    );
    let direct_reason = laravel::crypt::encrypt_string("direto")?;
    assert!(query!("UPDATE finance_titles SET status='cancelado',cancellation_reason_encrypted={direct_reason} WHERE firm_id={firm.id} AND id={invoice_title}")
        .update().await.is_err(), "the title trigger must reject a standalone invoice-title cancellation");
    let net = query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm.id} AND id={invoice_title}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let account = finance::create_account(
        firm.id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta de teste",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-01-01",
            audit_user_id: admin.id,
        },
    )
    .await?;
    let settlement_entry = finance::settle_title(
        firm.id,
        invoice_title,
        finance::NewSettlement {
            account_id: account,
            principal_cents: net,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-01-15",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let settlement =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={settlement_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert!(
        invoicing::cancel(firm.id, draft, "baixa ativa", admin.id)
            .await
            .is_err()
    );
    finance::undo_title_settlement(firm.id, settlement, member_id, admin.id, "2027-01-16").await?;
    invoicing::cancel(firm.id, draft, "baixa estornada", admin.id).await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={invoice_title}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelado")
    );
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={manual_title}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelada")
    );
    Ok(())
}

#[laravel::test]
async fn cancelled_invoice_tax_is_never_refunded_and_month_locks_serialize_same_payer(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    query!("UPDATE contacts SET is_company=true WHERE firm_id={firm.id} AND id={client.id}")
        .update()
        .await?;
    query!("UPDATE firms SET tax_regime='lucro_real' WHERE id={firm.id}")
        .update()
        .await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let (waived, _) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-03-01",
        "2027-03-01",
        15_000,
    )
    .await?;
    assert_eq!(
        query!("SELECT csrf_cents FROM invoices WHERE firm_id={firm.id} AND id={waived}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    invoicing::cancel(firm.id, waived, "fatura dispensada", admin.id).await?;
    let (after_waiver, _) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-03-01",
        "2027-03-02",
        15_000,
    )
    .await?;
    assert_eq!(
        query!("SELECT csrf_cents FROM invoices WHERE firm_id={firm.id} AND id={after_waiver}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    let (withheld, _) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-03-01",
        "2027-03-03",
        50_000,
    )
    .await?;
    assert_eq!(
        query!("SELECT csrf_cents FROM invoices WHERE firm_id={firm.id} AND id={withheld}")
            .scalar::<i64>()
            .await?,
        Some(3_023)
    );
    invoicing::cancel(firm.id, withheld, "fatura substituída", admin.id).await?;
    let (after_withholding, _) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-03-01",
        "2027-03-04",
        50_000,
    )
    .await?;
    assert_eq!(
        query!("SELECT csrf_cents FROM invoices WHERE firm_id={firm.id} AND id={after_withholding}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    let (different_month, _) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-04-01",
        "2027-04-01",
        15_000,
    )
    .await?;
    assert_eq!(
        query!("SELECT csrf_cents FROM invoices WHERE firm_id={firm.id} AND id={different_month}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    let other_client = create!(Contact::factory(){firm_id:firm.id,contact_type:"client",status:"active",name:"Outro cliente PJ",is_company:true}).await?;
    let other_case = create!(LegalCase::factory(){firm_id:firm.id,contact_id:Some(other_client.id),responsible_user_id:Some(admin.id)}).await?;
    let (different_client, _) = issue_invoice(
        firm.id,
        admin.id,
        other_client.id,
        other_case.id,
        category,
        "2027-03-01",
        "2027-03-05",
        50_000,
    )
    .await?;
    assert_eq!(
        query!("SELECT csrf_cents FROM invoices WHERE firm_id={firm.id} AND id={different_client}")
            .scalar::<i64>()
            .await?,
        Some(2_325)
    );

    let concurrent_client = create!(Contact::factory(){firm_id:firm.id,contact_type:"client",status:"active",name:"Cliente concorrente PJ",is_company:true}).await?;
    let concurrent_case = create!(LegalCase::factory(){firm_id:firm.id,contact_id:Some(concurrent_client.id),responsible_user_id:Some(admin.id)}).await?;
    let first_entry = approved_entry(firm.id, admin.id, concurrent_case.id, 15_000).await?;
    let second_entry = approved_entry(firm.id, admin.id, concurrent_case.id, 15_000).await?;
    let first = invoicing::create_draft(
        firm.id,
        concurrent_client.id,
        &[first_entry],
        "2027-05-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let second = invoicing::create_draft(
        firm.id,
        concurrent_client.id,
        &[second_entry],
        "2027-05-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let (first_result, second_result) = tokio::join!(
        invoicing::emit(firm.id, first, category, "2027-05-31", "2027-05-01", admin.id),
        invoicing::emit(firm.id, second, category, "2027-05-31", "2027-05-01", admin.id)
    );
    first_result?;
    second_result?;
    let withheld = query!(
        "SELECT csrf_cents FROM invoices WHERE firm_id={firm.id} AND id IN ({first},{second}) ORDER BY csrf_cents"
    )
    .select_as::<(i64,)>()
    .await?
    .into_iter()
    .map(|row| row.0)
    .collect::<Vec<_>>();
    assert_eq!(withheld, vec![0, 1_395]);
    Ok(())
}

#[laravel::test]
async fn numbering_is_per_firm_and_year_and_rollbacks_do_not_consume_a_number(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let (_, first_2028) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2028-01-01",
        "2028-01-02",
        10_000,
    )
    .await?;
    let (_, first_2027) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-01-01",
        "2027-01-02",
        10_000,
    )
    .await?;
    let (_, second_2027) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-02-01",
        "2027-02-02",
        10_000,
    )
    .await?;
    assert_eq!(
        (first_2028.as_str(), first_2027.as_str(), second_2027.as_str()),
        ("2028/000001", "2027/000001", "2027/000002")
    );

    let entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-03-01", false, None, None, admin.id).await?;
    query!("UPDATE firm_user SET active=false WHERE firm_id={firm.id} AND user_id={admin.id}")
        .update()
        .await?;
    assert!(
        invoicing::emit(firm.id, draft, category, "2027-03-31", "2027-03-01", admin.id)
            .await
            .is_err()
    );
    query!("UPDATE firm_user SET active=true WHERE firm_id={firm.id} AND user_id={admin.id}")
        .update()
        .await?;
    assert_eq!(
        invoicing::emit(firm.id, draft, category, "2027-03-31", "2027-03-01", admin.id).await?,
        "2027/000003"
    );

    let other_firm = Firm::factory().create().await?;
    query!("INSERT INTO firm_user(firm_id,user_id,profile_id,active) SELECT {other_firm.id},{admin.id},id,true FROM profiles WHERE name='Administrator'").insert().await?;
    let other_category = match query!(
        "SELECT id FROM finance_categories WHERE firm_id={other_firm.id} AND code='honorarios_contratuais'"
    )
    .scalar::<i64>()
    .await?
    {
        Some(id) => id,
        None => {
            finance::create_category(
                other_firm.id,
                "honorarios_contratuais",
                "Honorários",
                "receita",
                admin.id,
            )
            .await?
        }
    };
    let other_client=create!(Contact::factory(){firm_id:other_firm.id,contact_type:"client",status:"active",name:"Cliente em outra firma"}).await?;
    let other_case=create!(LegalCase::factory(){firm_id:other_firm.id,contact_id:Some(other_client.id),responsible_user_id:Some(admin.id)}).await?;
    let (_, other_number) = issue_invoice(
        other_firm.id,
        admin.id,
        other_client.id,
        other_case.id,
        other_category,
        "2027-01-01",
        "2027-01-02",
        10_000,
    )
    .await?;
    assert_eq!(other_number, "2027/000001");
    Ok(())
}

#[laravel::test]
async fn database_guards_reject_ciphertext_edits_and_moving_issued_items(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 20_000).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-06-01", false, None, None, admin.id).await?;
    invoicing::emit(firm.id, draft, category, "2027-06-30", "2027-06-01", admin.id).await?;
    assert!(
        query!("UPDATE invoices SET service_description='plain text' WHERE firm_id={firm.id} AND id={draft}")
            .update()
            .await
            .is_err()
    );
    let item =
        query!("SELECT id FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft} AND time_entry_id={entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let cipher = timesheets::encrypt_description("altered ciphertext")?;
    assert!(
        query!("UPDATE invoice_items SET description={cipher} WHERE firm_id={firm.id} AND id={item}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("DELETE FROM invoice_items WHERE firm_id={firm.id} AND id={item}")
            .delete()
            .await
            .is_err(),
        "issued invoice items must reject deletes"
    );
    let target_entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let target = invoicing::create_draft(
        firm.id,
        client.id,
        &[target_entry],
        "2027-06-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    assert!(
        query!("UPDATE invoice_items SET invoice_id={target} WHERE firm_id={firm.id} AND id={item}")
            .update()
            .await
            .is_err(),
        "the item guard must reject moving an issued item into a draft"
    );
    assert_eq!(
        query!("SELECT invoice_id FROM time_entries WHERE firm_id={firm.id} AND id={entry}")
            .scalar::<i64>()
            .await?,
        Some(draft)
    );
    Ok(())
}

#[laravel::test]
async fn competing_reservations_are_rejected_by_the_database_index(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 20_000).await?;
    let first =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-06-01", false, None, None, admin.id).await?;
    let other_entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let second = invoicing::create_draft(
        firm.id,
        client.id,
        &[other_entry],
        "2027-06-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let description = timesheets::encrypt_description("Serviços advocatícios")?;
    let competing=db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_draft_release','on',true)").statement().await?;
        tx.query("UPDATE time_entries SET invoice_id=NULL WHERE firm_id=$1 AND id=$2 AND invoice_id=$3")
            .bind(firm.id).bind(entry).bind(first).update().await?;
        tx.query("INSERT INTO invoice_items(firm_id,invoice_id,kind,time_entry_id,description,quantity_minutes,amount_cents,reservation_active)
            VALUES($1,$2,'tempo',$3,$4,60,20000,true)")
            .bind(firm.id).bind(second).bind(entry).bind(description).insert().await?;
        Ok(())
    }).await;
    assert!(
        competing.is_err(),
        "the partial unique index must reject two active reservations for one time entry"
    );
    Ok(())
}

#[laravel::test]
async fn draft_authorization_hides_case_items_and_restricts_manual_lines(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let manager = User::query()
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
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

    let malformed_hidden_draft = app
        .post("/erp/financeiro/faturamento")
        .acting_as(&manager)
        .json(json!({"client_id":client.id,"time_entry_ids":[entry],"competence_month":"not-a-month"}))
        .await;
    malformed_hidden_draft.assert_status(404);
    app.delete(format!("/erp/financeiro/faturamento/{draft}/itens/{item}"))
        .acting_as(&manager)
        .await
        .assert_status(404);
    let hidden_emit = app
        .post(format!("/erp/financeiro/faturamento/{draft}/emissao"))
        .acting_as(&manager)
        .json(json!({"category_id":"malformed","due_on":"bad"}))
        .await;
    hidden_emit.assert_status(404);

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

#[laravel::test]
async fn client_document_uses_immutable_snapshots_and_private_encrypted_history(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    query!("UPDATE legal_cases SET case_number='CN-SNAPSHOT-45',title='Never expose this live case title' WHERE firm_id={firm.id} AND id={case.id}")
        .update().await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 35_000).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let draft = invoicing::create_draft(
        firm.id,
        client.id,
        &[entry],
        "2027-06-01",
        false,
        None,
        Some("Texto interno"),
        admin.id,
    )
    .await?;
    invoicing::emit(firm.id, draft, category, "2027-06-30", "2027-06-01", admin.id).await?;
    query!("UPDATE legal_cases SET case_number='CN-LIVE-CHANGED',title='Changed title' WHERE firm_id={firm.id} AND id={case.id}")
        .update().await?;
    let list_response = app.get("/erp/financeiro/faturamento").acting_as(&admin).await;
    list_response
        .assert_ok()
        .assert_header("cache-control", "private, no-store");
    assert!(list_response.assert_inertia().page().encrypt_history);
    let client_response = app
        .get(format!("/erp/financeiro/faturamento/{draft}/cliente"))
        .acting_as(&admin)
        .await;
    client_response
        .assert_ok()
        .assert_header("cache-control", "private, no-store");
    let client_page = client_response.assert_inertia();
    assert!(client_page.page().encrypt_history);
    assert_eq!(client_page.prop("items.0.case_label").unwrap(), "CN-SNAPSHOT-45");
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
    let old_document = app
        .get(format!("/erp/financeiro/faturamento/{draft}/cliente"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(old_document.prop("invoice.status").unwrap(), "cancelada");
    assert_eq!(old_document.prop("items.0.minutes").unwrap(), 60);
    assert_eq!(old_document.prop("items.0.worked_on").unwrap(), "2027-02-01");
    assert_eq!(old_document.prop("items.0.amount_cents").unwrap(), "35000");
    assert!(
        query!("SELECT cancellation_txid FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<i64>()
            .await?
            .is_some()
    );
    Ok(())
}

#[laravel::test]
async fn nsfe_xml_is_encrypted_downloadable_immutable_and_idempotent(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
    let (draft, _) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap(),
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
    let encrypted = query!("SELECT nsfe_xml_encrypted FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_ne!(encrypted, std::str::from_utf8(xml).unwrap());
    assert_eq!(
        query!("SELECT nsfe_xml_encrypted FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap()
            .as_str(),
        std::str::from_utf8(xml).unwrap()
    );
    app.get(format!("/erp/financeiro/faturamento/{draft}/nsfe.xml"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_header("content-type", "application/xml; charset=utf-8")
        .assert_header("cache-control", "private, no-store");
    let identical = app
        .patch(format!("/erp/financeiro/faturamento/{draft}/nsfe"))
        .acting_as(&admin)
        .json(json!({"nsfe_number":"NFS-45","nsfe_issued_on":"2027-06-02"}))
        .await;
    identical.assert_status(200);
    assert_eq!(identical.json(), json!({"unchanged":true}));
    let inertia_noop = app
        .patch(format!("/erp/financeiro/faturamento/{draft}/nsfe"))
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({"nsfe_number":"NFS-45","nsfe_issued_on":"2027-06-02"}))
        .await;
    inertia_noop.assert_ok().assert_inertia();
    app.patch(format!("/erp/financeiro/faturamento/{draft}/nsfe"))
        .acting_as(&admin)
        .json(json!({"nsfe_number":"NFS-46","nsfe_issued_on":"2027-06-02"}))
        .await
        .assert_status(422);
    assert!(
        query!("UPDATE invoices SET nsfe_number='NFS-46' WHERE firm_id={firm.id} AND id={draft}")
            .update()
            .await
            .is_err()
    );
    Ok(())
}

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

#[laravel::test(app = app_with_previous_key)]
async fn draft_free_text_and_manual_item_descriptions_rotate_from_previous_key(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup(&app).await?;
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
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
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
    let old_key = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?;
    let old_free_text = old_key.encrypt_string("Texto livre legado")?;
    let old_item_text = old_key.encrypt_string("Descrição manual legado")?;
    let old_service = old_key.encrypt_string("Descrição de serviço legada")?;
    let old_canceled_text = old_key.encrypt_string("Texto cancelado legado")?;
    let old_canceled_item = old_key.encrypt_string("Descrição cancelada legada")?;
    let old_cancellation_reason = old_key.encrypt_string("Motivo de cancelamento legado")?;
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_key_rotation','on',true)")
            .statement()
            .await?;
        tx.query("UPDATE invoices SET free_text_encrypted=$1,service_description=$2 WHERE firm_id=$3 AND id=$4")
            .bind(old_free_text)
            .bind(old_service.clone())
            .bind(firm.id)
            .bind(draft)
            .update()
            .await?;
        tx.query("UPDATE invoices SET service_description=$1,free_text_encrypted=$2 WHERE firm_id=$3 AND id=$4")
            .bind(old_service)
            .bind(old_canceled_text)
            .bind(firm.id)
            .bind(canceled)
            .update()
            .await?;
        tx.query("UPDATE invoices SET cancellation_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_cancellation_reason)
            .bind(firm.id)
            .bind(canceled)
            .update()
            .await?;
        tx.query("UPDATE invoice_items SET description=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_item_text)
            .bind(firm.id)
            .bind(item)
            .update()
            .await?;
        tx.query("UPDATE invoice_items SET description=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_canceled_item)
            .bind(firm.id)
            .bind(canceled_item)
            .update()
            .await?;
        Ok(())
    })
    .await?;
    app.command("sealed:rotate-keys").await.assert_successful();
    let free_text = query!("SELECT free_text_encrypted FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    let item_text = query!("SELECT description FROM invoice_items WHERE firm_id={firm.id} AND id={item}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    let canceled_text = query!("SELECT free_text_encrypted FROM invoices WHERE firm_id={firm.id} AND id={canceled}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    let canceled_item_text =
        query!("SELECT description FROM invoice_items WHERE firm_id={firm.id} AND id={canceled_item}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    let service_text = query!("SELECT service_description FROM invoices WHERE firm_id={firm.id} AND id={canceled}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    let issued_service_text = query!("SELECT service_description FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    let cancellation_reason =
        query!("SELECT cancellation_reason_encrypted FROM invoices WHERE firm_id={firm.id} AND id={canceled}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert!(!free_text.uses_previous_key());
    assert!(!item_text.uses_previous_key());
    assert!(!canceled_text.uses_previous_key());
    assert!(!canceled_item_text.uses_previous_key());
    assert!(!service_text.uses_previous_key());
    assert!(!issued_service_text.uses_previous_key());
    assert!(!cancellation_reason.uses_previous_key());
    assert_eq!(free_text.as_str(), "Texto livre legado");
    assert_eq!(item_text.as_str(), "Descrição manual legado");
    assert_eq!(canceled_text.as_str(), "Texto cancelado legado");
    assert_eq!(canceled_item_text.as_str(), "Descrição cancelada legada");
    assert_eq!(service_text.as_str(), "Descrição de serviço legada");
    assert_eq!(issued_service_text.as_str(), "Descrição de serviço legada");
    assert_eq!(cancellation_reason.as_str(), "Motivo de cancelamento legado");
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("emitida")
    );
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm.id} AND id={canceled}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelada")
    );
    Ok(())
}

#[laravel::test]
async fn invoice_expense_reservations_serialize_reimbursement_and_release_on_cancellation(
    app: Application,
) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup(&app).await?;
    let missing_receipt = reimbursable_expense(firm.id, admin.id, case.id, 3_000).await?;
    assert!(
        invoicing::create_draft_with_expenses(
            firm.id,
            client.id,
            &[],
            &[missing_receipt],
            "2027-02-01",
            false,
            None,
            None,
            admin.id
        )
        .await
        .is_err()
    );
    assert_eq!(
        query!("SELECT invoice_id FROM case_expenses WHERE firm_id={firm.id} AND id={missing_receipt}")
            .scalar::<Option<i64>>()
            .await?
            .flatten(),
        None
    );
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 12_345).await?;
    add_expense_receipt(firm.id, expense_id).await?;
    let expense_ids = [expense_id];
    let first = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[],
        &expense_ids,
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    );
    let second = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[],
        &expense_ids,
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    );
    let (first, second) = tokio::join!(first, second);
    assert_ne!(
        first.is_ok(),
        second.is_ok(),
        "only one concurrent invoice may reserve an expense"
    );
    let draft = first
        .ok()
        .or_else(|| second.ok())
        .expect("one invoice reservation succeeds");
    assert!(
        invoicing::create_draft_with_expenses(
            firm.id,
            client.id,
            &[],
            &[expense_id],
            "2027-02-01",
            false,
            None,
            None,
            admin.id
        )
        .await
        .is_err(),
        "a reserved expense cannot be billed twice"
    );
    assert_eq!(
        query!("SELECT invoice_id FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<i64>()
            .await?,
        Some(draft)
    );
    assert!(
        invoicing::draft_items(firm.id, draft)
            .await?
            .iter()
            .any(|item| item.kind == "despesa"
                && item.amount_cents == "12345"
                && item.description == "Reembolso de despesas")
    );
    let item_id =
        query!("SELECT id FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft} AND kind='despesa'")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={draft} AND action='finance.invoice.item_added'")
        .scalar::<serde_json::Value>().await?.unwrap(),json!({"kind":"despesa","item_id":item_id}));
    let member_id = query!("SELECT id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert!(
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-02-28", member_id, admin.id)
            .await
            .is_err(),
        "an invoice reservation blocks a separate reimbursement title"
    );
    let fee_category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(
        invoicing::emit(firm.id, draft, fee_category, "2027-02-28", "2027-02-01", admin.id).await?,
        "2027/000001"
    );
    let title = query!("SELECT expense_receivable_title_id FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert_eq!(
        query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm.id} AND id={title}")
            .scalar::<i64>()
            .await?,
        Some(12_345)
    );
    assert_eq!(query!("SELECT code FROM finance_categories fc JOIN finance_titles ft ON ft.firm_id=fc.firm_id AND ft.category_id=fc.id WHERE ft.firm_id={firm.id} AND ft.id={title}")
        .scalar::<String>().await?.as_deref(),Some("reembolso_despesas"));
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={draft} AND action='finance.invoice.issued'")
        .scalar::<serde_json::Value>().await?.unwrap(),json!({"kind":"invoice","expense_title_id":title}));
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("em_reembolso")
    );
    invoicing::cancel(firm.id, draft, "Cancelamento para liberar despesa", admin.id).await?;
    assert_eq!(
        query!("SELECT invoice_id,status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .select_one_as::<(Option<i64>, String)>()
            .await?
            .unwrap(),
        (None, "registrada".to_owned())
    );
    assert_eq!(query!("SELECT active FROM case_expense_title_links WHERE firm_id={firm.id} AND expense_id={expense_id} AND title_id={title}")
        .scalar::<bool>().await?,Some(false));
    Ok(())
}

#[laravel::test]
async fn opposing_receipt_reduces_draft_amount_until_the_line_is_refreshed(app: Application) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup(&app).await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 10_000).await?;
    add_expense_receipt(firm.id, expense_id).await?;
    let draft = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[],
        &[expense_id],
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let account_id = bank_account(firm.id, admin.id).await?;
    let member_id = query!("SELECT id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    case_expenses::opponent_reimbursement(
        firm.id,
        expense_id,
        account_id,
        4_000,
        "2027-02-10",
        member_id,
        admin.id,
    )
    .await?;
    let fee_category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let error = invoicing::emit(firm.id, draft, fee_category, "2027-02-28", "2027-02-01", admin.id)
        .await
        .unwrap_err();
    assert!(format!("{error:?}").contains("O valor a reembolsar da despesa mudou; atualize o rascunho"));
    invoicing::refresh_case_expense_item(
        firm.id,
        draft,
        query!("SELECT id FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft} AND kind='despesa'")
            .scalar::<i64>()
            .await?
            .unwrap(),
        admin.id,
    )
    .await?;
    assert_eq!(
        query!(
            "SELECT amount_cents FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft} AND kind='despesa'"
        )
        .scalar::<i64>()
        .await?,
        Some(6_000),
    );
    invoicing::emit(firm.id, draft, fee_category, "2027-02-28", "2027-02-01", admin.id).await?;
    assert_eq!(
        query!("SELECT expense_cents FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<i64>()
            .await?,
        Some(6_000),
    );
    Ok(())
}

#[laravel::test]
async fn opposing_receipt_on_an_issued_invoice_allocates_to_the_recorded_second_expense(
    app: Application,
) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup(&app).await?;
    let first = reimbursable_expense(firm.id, admin.id, case.id, 10_000).await?;
    let second = reimbursable_expense(firm.id, admin.id, case.id, 10_000).await?;
    add_expense_receipt(firm.id, first).await?;
    add_expense_receipt(firm.id, second).await?;
    let expense_ids = [first, second];
    let draft = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[],
        &expense_ids,
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let fee_category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    invoicing::emit(firm.id, draft, fee_category, "2027-02-28", "2027-02-01", admin.id).await?;
    let title_id = query!("SELECT expense_receivable_title_id FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let account_id = bank_account(firm.id, admin.id).await?;
    let member_id = query!("SELECT id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let entry_id =
        case_expenses::opponent_reimbursement(firm.id, second, account_id, 4_000, "2027-02-10", member_id, admin.id)
            .await?;
    let settlement_id =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={entry_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(
        query!("SELECT expense_id,amount_cents,source FROM case_expense_settlement_allocations WHERE firm_id={firm.id} AND settlement_id={settlement_id}")
            .select_one_as::<(i64,i64,String)>().await?,
        Some((second, 4_000, "opposing_party".to_owned())),
    );
    assert_eq!(
        query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<i64>()
            .await?,
        Some(20_000),
    );
    Ok(())
}

#[laravel::test]
async fn invoice_expense_reservation_rejects_direct_reassignment_and_releases_on_line_or_draft_removal(
    app: Application,
) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup(&app).await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 8_000).await?;
    add_expense_receipt(firm.id, expense_id).await?;
    let draft = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[],
        &[expense_id],
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 3_000).await?;
    let other_draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-02-01", false, None, None, admin.id).await?;
    assert!(
        db::transaction(async |tx| {
            tx.query("SELECT set_config('actaz.case_expense_invoice','on',true)")
                .statement()
                .await?;
            tx.query("UPDATE case_expenses SET invoice_id=$1 WHERE firm_id=$2 AND id=$3")
                .bind(other_draft)
                .bind(firm.id)
                .bind(expense_id)
                .update()
                .await?;
            Ok(())
        })
        .await
        .is_err(),
        "direct reservation reassignment between drafts must fail"
    );
    assert_eq!(
        query!("SELECT invoice_id FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<i64>()
            .await?,
        Some(draft),
    );
    let item_id =
        query!("SELECT id FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft} AND kind='despesa'")
            .scalar::<i64>()
            .await?
            .unwrap();
    invoicing::remove_draft_item(firm.id, draft, item_id, admin.id).await?;
    assert_eq!(
        query!("SELECT invoice_id FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<Option<i64>>()
            .await?
            .flatten(),
        None,
    );
    assert!(query!("INSERT INTO invoice_items(firm_id,invoice_id,kind,case_expense_id,description,amount_cents,legal_case_id_snapshot,case_number_snapshot)
        VALUES({firm.id},{draft},'despesa',{expense_id},'Reembolso de despesas',8000,{case.id},'case reference')")
        .insert().await.is_err(), "a reimbursement line without a reservation must fail at the database");
    invoicing::add_case_expense(firm.id, draft, expense_id, admin.id).await?;
    invoicing::delete_draft(firm.id, draft, admin.id).await?;
    assert_eq!(
        query!("SELECT invoice_id FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<Option<i64>>()
            .await?
            .flatten(),
        None,
    );
    invoicing::delete_draft(firm.id, other_draft, admin.id).await?;
    Ok(())
}

#[laravel::test]
async fn expense_title_creation_racing_invoice_reservation_has_one_winner(app: Application) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup(&app).await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 8_000).await?;
    add_expense_receipt(firm.id, expense_id).await?;
    let expense_ids = [expense_id];
    let member_id = query!("SELECT id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let draft = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[],
        &expense_ids,
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    );
    let reimbursement = case_expenses::request_reimbursement(firm.id, &expense_ids, "2027-02-28", member_id, admin.id);
    let (draft, reimbursement) = tokio::join!(draft, reimbursement);
    assert_ne!(
        draft.is_ok(),
        reimbursement.is_ok(),
        "exactly one reservation path may commit"
    );
    if let Ok(draft) = draft {
        assert_eq!(
            query!("SELECT invoice_id FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
                .scalar::<i64>()
                .await?,
            Some(draft),
        );
        invoicing::delete_draft(firm.id, draft, admin.id).await?;
    } else {
        assert!(
            query!("SELECT active FROM case_expense_title_links WHERE firm_id={firm.id} AND expense_id={expense_id}")
                .scalar::<bool>()
                .await?
                .unwrap_or(false)
        );
    }
    Ok(())
}

#[laravel::test]
async fn emission_rejects_an_expense_without_a_receipt(app: Application) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup(&app).await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 8_000).await?;
    let receipt_id = add_expense_receipt(firm.id, expense_id).await?;
    let draft = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[],
        &[expense_id],
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let receipt = query!(
        "SELECT id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted
        FROM case_expense_receipts WHERE firm_id={firm.id} AND id={receipt_id}"
    )
    .select_one_as::<(i64, String, String, i64, String, String, String)>()
    .await?
    .unwrap();
    let fee_category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let error = db::transaction(async |tx| {
        tx.query("ALTER TABLE case_expense_receipts DISABLE TRIGGER case_expense_receipts_guard").statement().await?;
        tx.query("DELETE FROM case_expense_receipts WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(receipt_id).delete().await?;
        let result = invoicing::emit_in_transaction(
            tx, firm.id, draft, Some(fee_category), Some("2027-02-28"), Some("2027-02-01"), admin.id,
        ).await;
        tx.query("INSERT INTO case_expense_receipts(id,firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)")
            .bind(receipt.0).bind(firm.id).bind(expense_id).bind(receipt.1).bind(receipt.2).bind(receipt.3)
            .bind(receipt.4).bind(receipt.5).bind(receipt.6).insert().await?;
        tx.query("ALTER TABLE case_expense_receipts ENABLE TRIGGER case_expense_receipts_guard").statement().await?;
        match result {
            Ok(_) => Ok("emission unexpectedly accepted the missing receipt".to_owned()),
            Err(error) => Ok(format!("{error:?}")),
        }
    }).await?;
    assert!(error.contains("Cada despesa reembolsável precisa de ao menos um comprovante."));
    Ok(())
}

#[laravel::test]
async fn mixed_invoice_keeps_fee_and_expense_subtotals_separate_and_masks_sealed_expense(
    app: Application,
) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup(&app).await?;
    query!("UPDATE contacts SET is_company=true WHERE firm_id={firm.id} AND id={client.id}")
        .update()
        .await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm.id}")
        .update()
        .await?;
    let mut sealed_case = LegalCase::find_or_fail(case.id).await?;
    sealed_case.seal(admin.id).await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 25_000).await?;
    add_expense_receipt(firm.id, expense_id).await?;
    let queue_page = app
        .get("/erp/financeiro/faturamento")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(
        queue_page.prop("expense_queue.0.case_label").unwrap(),
        "Processo restrito"
    );
    assert!(queue_page.prop("expense_queue.0.legal_case_id").is_none());
    let entry = approved_entry(firm.id, admin.id, case.id, 1_000_000).await?;
    let draft = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[entry],
        &[expense_id],
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let expense_item = query!(
        "SELECT id,description FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft} AND kind='despesa'"
    )
    .select_one_as::<(i64, Encrypted<String>)>()
    .await?
    .unwrap();
    assert_eq!(expense_item.1.as_str(), "Reembolso de despesas");
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={draft} AND action='finance.invoice.item_added'")
        .scalar::<serde_json::Value>().await?.unwrap(),json!({"kind":"despesa","item_id":expense_item.0}));
    let fee_category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let reimbursement_category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='reembolso_despesas'")
            .scalar::<i64>()
            .await?
            .unwrap();
    app.post(format!("/erp/financeiro/faturamento/{draft}/emissao"))
        .acting_as(&admin)
        .json(json!({"category_id":reimbursement_category,"issued_on":"2027-02-01","due_on":"2027-02-28"}))
        .await
        .assert_status(422);
    invoicing::emit(firm.id, draft, fee_category, "2027-02-28", "2027-02-01", admin.id).await?;
    assert_eq!(query!("SELECT gross_cents,expense_cents,irrf_cents,csrf_cents,net_cents FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .select_one_as::<(i64,i64,i64,i64,i64)>().await?.unwrap(),(1_000_000,25_000,15_000,46_500,963_500));
    let titles=query!("SELECT i.receivable_title_id,i.expense_receivable_title_id FROM invoices i WHERE i.firm_id={firm.id} AND i.id={draft}")
        .select_one_as::<(Option<i64>,Option<i64>)>().await?.unwrap();
    let (fee_title, expense_title) = (titles.0.unwrap(), titles.1.unwrap());
    assert_eq!(
        query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm.id} AND id={fee_title}")
            .scalar::<i64>()
            .await?,
        Some(938_500)
    );
    assert_eq!(
        query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm.id} AND id={expense_title}")
            .scalar::<i64>()
            .await?,
        Some(25_000)
    );
    assert_eq!(query!("SELECT fc.code FROM finance_titles ft JOIN finance_categories fc ON fc.firm_id=ft.firm_id AND fc.id=ft.category_id WHERE ft.firm_id={firm.id} AND ft.id={fee_title}")
        .scalar::<String>().await?.as_deref(),Some("honorarios_contratuais"));
    assert_eq!(query!("SELECT fc.code FROM finance_titles ft JOIN finance_categories fc ON fc.firm_id=ft.firm_id AND fc.id=ft.category_id WHERE ft.firm_id={firm.id} AND ft.id={expense_title}")
        .scalar::<String>().await?.as_deref(),Some("reembolso_despesas"));
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={draft} AND action='finance.invoice.issued'")
        .scalar::<serde_json::Value>().await?.unwrap(),json!({"kind":"invoice","fee_title_id":fee_title,"expense_title_id":expense_title}));
    let service_description = query!("SELECT service_description FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    assert_eq!(
        service_description.as_str(),
        "Honorários advocatícios — Fatura nº 2027/000001 — Ref. 02/2027"
    );
    let client_view = app
        .get(format!("/erp/financeiro/faturamento/{draft}/cliente"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    let expense_line = client_view
        .prop("items")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "despesa")
        .unwrap();
    assert_eq!(expense_line["case_label"], "Processo restrito");
    assert!(expense_line["amount_cents"].is_null());
    assert!(expense_line.get("legal_case_id").is_none());
    Ok(())
}

#[laravel::test]
async fn emission_returns_not_found_for_a_hidden_expense_case(app: Application) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup(&app).await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 8_000).await?;
    add_expense_receipt(firm.id, expense_id).await?;
    let draft = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[],
        &[expense_id],
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let mut sealed_case = LegalCase::find_or_fail(case.id).await?;
    sealed_case.seal(admin.id).await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    grant_finance_permission(firm.id, collaborator.id, "finance.view").await?;
    grant_finance_permission(firm.id, collaborator.id, "finance.manage").await?;
    let fee_category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    app.post(format!("/erp/financeiro/faturamento/{draft}/emissao"))
        .acting_as(&collaborator)
        .json(json!({"category_id":fee_category,"issued_on":"2027-02-01","due_on":"2027-02-28"}))
        .await
        .assert_status(404);
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("rascunho"),
    );
    Ok(())
}

#[laravel::test]
async fn invoice_expense_routes_hide_foreign_and_inaccessible_ids_and_authorize_first(
    app: Application,
) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup(&app).await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 12_000).await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    grant_finance_permission(firm.id, collaborator.id, "finance.view").await?;
    grant_finance_permission(firm.id, collaborator.id, "finance.manage").await?;
    let mut sealed_case = LegalCase::find_or_fail(case.id).await?;
    sealed_case.seal(admin.id).await?;
    app.post("/erp/financeiro/faturamento")
        .acting_as(&collaborator)
        .json(json!({"client_id":client.id,"time_entry_ids":[],"expense_ids":[expense_id],"competence_month":"bad"}))
        .await
        .assert_status(404);

    let other_firm = Firm::factory().create().await?;
    let other_client =
        create!(Contact::factory(){firm_id:other_firm.id,contact_type:"client",status:"active",name:"Cliente externo"})
            .await?;
    let other_case=create!(LegalCase::factory(){firm_id:other_firm.id,contact_id:Some(other_client.id),responsible_user_id:Some(admin.id)}).await?;
    query!("INSERT INTO firm_user(firm_id,user_id,profile_id,active) SELECT {other_firm.id},{admin.id},id,true FROM profiles WHERE name='Administrator'").insert().await?;
    let foreign_expense = reimbursable_expense(other_firm.id, admin.id, other_case.id, 9_000).await?;
    app.post("/erp/financeiro/faturamento")
        .acting_as(&admin)
        .json(
            json!({"client_id":client.id,"time_entry_ids":[],"expense_ids":[foreign_expense],"competence_month":"bad"}),
        )
        .await
        .assert_status(404);

    let entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-02-01", false, None, None, admin.id).await?;
    app.post(format!("/erp/financeiro/faturamento/{draft}/itens/despesas"))
        .acting_as(
            &User::query()
                .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
                .first_or_fail()
                .await?,
        )
        .json(json!({"expense_id":"invalid"}))
        .await
        .assert_status(403);
    Ok(())
}

async fn title_id_for_number(firm_id: i64, number: &str) -> laravel::Result<i64> {
    query!("SELECT receivable_title_id FROM invoices WHERE firm_id={firm_id} AND invoice_number={number}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}
