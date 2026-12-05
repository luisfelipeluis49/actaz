use app::models::{Contact, Firm, LegalCase, User};
use app::seeders;
use app::services::{finance, invoicing, timesheets};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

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
    query!(
        "UPDATE invoices SET nsfe_number='NFS-45',nsfe_issued_on='2027-02-20' WHERE firm_id={firm.id} AND id={draft}"
    )
    .update()
    .await?;
    let title_id = title_id_for_number(firm.id, &number).await?;
    let abuse = db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_cancel','on',true)").statement().await?;
        finance::cancel_title_in_transaction(tx, firm.id, title_id, "tentativa de abuso", admin.id).await?;
        tx.query("UPDATE invoices SET status='cancelada',cancellation_reason='tentativa de abuso' WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(draft).update().await?;
        tx.query("UPDATE invoice_items SET reservation_active=false WHERE firm_id=$1 AND invoice_id=$2")
            .bind(firm.id).bind(draft).update().await?;
        tx.query("UPDATE time_entries SET status='aprovado',invoice_id=NULL,minutes=minutes+1 WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(entry).update().await?;
        Ok(())
    }).await;
    assert!(
        abuse.is_err(),
        "the cancellation exception must not permit minute changes"
    );
    let rate_abuse = db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_cancel','on',true)").statement().await?;
        finance::cancel_title_in_transaction(tx, firm.id, title_id, "tentativa de abuso", admin.id).await?;
        tx.query("UPDATE invoices SET status='cancelada',cancellation_reason='tentativa de abuso' WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(draft).update().await?;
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
    assert!(client_view.prop("items.0.member_name").unwrap().is_null());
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
        .json(json!({"client_id":client.id,"time_entry_ids":[foreign_entry],"competence_month":"2027-03-01"}))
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
        .json(json!({"category_id":foreign_category,"due_on":"2027-03-31","issued_on":"2027-03-01"}))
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
    assert!(
        subtotals.iter().all(|item| item["kind"] == "subtotal"
            && item["member_name"].is_null()
            && item["amount_cents"].is_string())
    );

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
    assert!(single_view.prop("items.0.member_name").unwrap().is_null());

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
        assert!(masked_view.prop("items.0.member_name").unwrap().is_null());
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
    let old_key = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?;
    let old_free_text = old_key.encrypt_string("Texto livre legado")?;
    let old_item_text = old_key.encrypt_string("Descrição manual legado")?;
    query!("UPDATE invoices SET free_text_encrypted={old_free_text} WHERE firm_id={firm.id} AND id={draft}")
        .update()
        .await?;
    query!("UPDATE invoice_items SET description={old_item_text} WHERE firm_id={firm.id} AND id={item}")
        .update()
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
    assert!(!free_text.uses_previous_key());
    assert!(!item_text.uses_previous_key());
    assert_eq!(free_text.as_str(), "Texto livre legado");
    assert_eq!(item_text.as_str(), "Descrição manual legado");
    Ok(())
}

async fn title_id_for_number(firm_id: i64, number: &str) -> laravel::Result<i64> {
    query!("SELECT id FROM finance_titles WHERE firm_id={firm_id} AND document_number={number}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}
