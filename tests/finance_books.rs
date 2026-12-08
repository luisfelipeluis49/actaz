use app::config::filesystems::CASE_EXPENSE_RECEIPTS_DISK;
use app::models::{Contact, Firm, LegalCase, User};
use app::seeders;
use app::services::{case_expenses, client_funds, finance, finance_books, invoicing, timesheets};
use laravel::crypt::{Cipher, Encrypter};
use laravel::db::query;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;
use sha2::Digest;

async fn setup(app: &Application) -> laravel::Result<(Firm, User, User)> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin").await?;
    let collaborator = user("colaborador").await?;
    Ok((firm, admin, collaborator))
}

async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn member_id(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code={code}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn account(firm_id: i64, admin: &User, name: &str) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name,
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-01-01",
            audit_user_id: admin.id,
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn entry(
    firm_id: i64,
    admin: &User,
    account_id: i64,
    category_id: i64,
    direction: &str,
    occurred_on: &str,
    competence_month: &str,
    cents: i64,
    description: &str,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
) -> laravel::Result<i64> {
    finance::create_entry(
        firm_id,
        finance::NewEntry {
            account_id,
            category_id,
            amount_cents: cents,
            direction,
            occurred_on,
            competence_month,
            description,
            contact_id,
            legal_case_id,
            created_by: member_id(firm_id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await
}

async fn grant_permission(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let permission_id = query!("SELECT id FROM permissions WHERE key={key}")
        .scalar::<i64>()
        .await?
        .unwrap();
    query!("INSERT INTO profile_permission(profile_id,permission_id) VALUES ({profile_id},{permission_id}) ON CONFLICT DO NOTHING").insert().await?;
    Ok(())
}

async fn foreign_firm(firm: &Firm, admin: &User) -> laravel::Result<(i64, i64)> {
    let other = Firm::factory().create().await?;
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    query!("INSERT INTO firm_user(firm_id,user_id,profile_id,active,created_at,updated_at) VALUES ({other.id},{admin.id},{profile_id},true,now(),now())").insert().await?;
    let other_member = query!("SELECT id FROM firm_user WHERE firm_id={other.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    Ok((other.id, other_member))
}

async fn approved_time_entry(firm_id: i64, admin: &User, case_id: i64, rate: i64) -> laravel::Result<i64> {
    let membership_id = member_id(firm_id, admin.id).await?;
    let encrypted = timesheets::encrypt_description("Atividade interna de teste")?;
    Ok(query!("INSERT INTO time_entries(firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
        VALUES ({firm_id},{membership_id},{case_id},'2027-02-01',60,{encrypted},true,'aprovado',{rate},'associado_pleno') RETURNING id")
        .scalar::<i64>().await?.unwrap())
}

async fn issue_invoice(
    firm_id: i64,
    admin: &User,
    client_id: i64,
    case_id: i64,
    category_id: i64,
    issued_on: &str,
    rate: i64,
) -> laravel::Result<i64> {
    let entry = approved_time_entry(firm_id, admin, case_id, rate).await?;
    let draft =
        invoicing::create_draft(firm_id, client_id, &[entry], "2027-02-01", false, None, None, admin.id).await?;
    invoicing::emit(firm_id, draft, category_id, "2027-12-31", issued_on, admin.id).await?;
    Ok(draft)
}

async fn stored_receipt(firm_id: i64, expense_id: i64, age_hours: i64) -> laravel::Result<i64> {
    let bytes = b"%PDF-1.7\nreceipt\n%%EOF";
    let token = query!("SELECT gen_random_uuid()::text")
        .scalar::<String>()
        .await?
        .unwrap();
    let key = format!("case-expenses/{firm_id}/{expense_id}/{token}.enc");
    let data_key = Encrypter::generate_key(Cipher::Aes256Gcm);
    let encrypter = Encrypter::new(data_key.as_bytes(), Cipher::Aes256Gcm)?;
    let encrypted = encrypter.encrypt(hex::encode(bytes))?.into_bytes();
    storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?.put(&key, encrypted).await?;
    let filename = laravel::crypt::encrypt_string("receipt.pdf")?;
    let wrapped = laravel::crypt::encrypt_string(&data_key)?;
    let checksum = hex::encode(sha2::Sha256::digest(bytes));
    let size_bytes = bytes.len() as i64;
    Ok(query!("INSERT INTO case_expense_receipts(firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted,created_at)
        VALUES ({firm_id},{expense_id},{key},{checksum},{size_bytes},'application/pdf',{filename},{wrapped},now()-({age_hours} * interval '1 hour')) RETURNING id")
        .scalar::<i64>().await?.unwrap())
}

#[laravel::test]
async fn shared_retention_date_uses_last_activity_and_the_later_mandate_date(app: Application) -> laravel::Result<()> {
    let (firm, _, _) = setup(&app).await?;
    let client =
        create!(Contact::factory() { firm_id: firm.id, contact_type: "client", name: "Cliente retenção" }).await?;
    let first = query!("SELECT finance_document_retention_until({firm.id},{client.id},DATE '2027-04-15')::text")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(first, "2033-01-01");
    query!("UPDATE contacts SET contract_mandate_ended_on='2031-01-01' WHERE firm_id={firm.id} AND id={client.id}")
        .update()
        .await?;
    let mandate = query!("SELECT finance_document_retention_until({firm.id},{client.id},DATE '2027-04-15')::text")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(mandate, "2036-01-01");
    Ok(())
}

#[laravel::test]
async fn receipt_retention_cutoff_is_first_day_after_year_plus_five_in_sao_paulo(
    _app: Application,
) -> laravel::Result<()> {
    let cutoff = query!("SELECT
        ((TIMESTAMPTZ '2033-01-01 02:59:59+00' AT TIME ZONE 'America/Sao_Paulo')::date >
          (make_date(EXTRACT(YEAR FROM (TIMESTAMPTZ '2027-04-15 12:00:00+00' AT TIME ZONE 'America/Sao_Paulo'))::int+6,1,1)-1)),
        ((TIMESTAMPTZ '2033-01-01 03:00:00+00' AT TIME ZONE 'America/Sao_Paulo')::date >
          (make_date(EXTRACT(YEAR FROM (TIMESTAMPTZ '2027-04-15 12:00:00+00' AT TIME ZONE 'America/Sao_Paulo'))::int+6,1,1)-1))")
        .select_one_as::<(bool, bool)>().await?.unwrap();
    assert_eq!(cutoff, (false, true));
    Ok(())
}

#[laravel::test]
async fn budgets_can_be_saved_copied_and_rounded_half_up(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let rent = category(firm.id, "aluguel").await?;
    let budget_id = finance_books::save_budget(
        firm.id,
        2027,
        &[(rent, 4, 1)],
        member_id(firm.id, admin.id).await?,
        admin.id,
    )
    .await?;
    assert_eq!(finance_books::budget_lines(firm.id, 2027).await?[0].planned_cents, "1");
    let saved_metadata = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.budget.saved' AND subject_id={budget_id}")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(saved_metadata, json!({"kind":"budget","line_count":1}));
    finance_books::save_budget(
        firm.id,
        2027,
        &[(rent, 4, 9)],
        member_id(firm.id, admin.id).await?,
        admin.id,
    )
    .await?;
    assert_eq!(finance_books::budget_lines(firm.id, 2027).await?[0].planned_cents, "9");
    let copied = finance_books::copy_budget(
        firm.id,
        2027,
        2028,
        5_000,
        member_id(firm.id, admin.id).await?,
        admin.id,
    )
    .await?;
    let copied_row = finance_books::budget_lines(firm.id, 2028).await?.remove(0);
    assert_eq!(copied_row.planned_cents, "14");
    assert_ne!(budget_id, copied);
    let metadata = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.budget.copied' AND subject_id={copied}")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(metadata, json!({"kind":"budget_copy","from_year":2027,"to_year":2028}));
    assert!(
        finance_books::copy_budget(firm.id, 2027, 2028, 0, member_id(firm.id, admin.id).await?, admin.id,)
            .await
            .is_err()
    );
    app.post("/erp/financeiro/orcamento/copias")
        .acting_as(&admin)
        .json(json!({"from_year":2027,"to_year":2028,"adjustment_bps":0}))
        .await
        .assert_status(422);
    Ok(())
}

#[laravel::test]
async fn budgets_include_actual_only_rows_reversals_and_cross_year_exports(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}").update().await?;
    let bank = account(firm.id, &admin, "Orçamento reversões").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let expense = category(firm.id, "software").await?;
    let personal = category(firm.id, "despesa_pessoal").await?;
    let revenue_dec = entry(
        firm.id,
        &admin,
        bank,
        revenue,
        "entrada",
        "2027-12-20",
        "2027-12-01",
        300,
        "Receita",
        None,
        None,
    )
    .await?;
    let expense_dec = entry(
        firm.id,
        &admin,
        bank,
        expense,
        "saida",
        "2027-12-21",
        "2027-12-01",
        200,
        "Despesa",
        None,
        None,
    )
    .await?;
    let personal_dec = entry(
        firm.id,
        &admin,
        bank,
        personal,
        "saida",
        "2027-12-22",
        "2027-12-01",
        90,
        "Pessoal",
        None,
        None,
    )
    .await?;
    entry(
        firm.id,
        &admin,
        bank,
        revenue,
        "entrada",
        "2027-03-12",
        "2027-03-01",
        400,
        "Só realizado",
        None,
        None,
    )
    .await?;
    let created_by = member_id(firm.id, admin.id).await?;
    finance::reverse_entry(
        firm.id,
        revenue_dec,
        "Estorno da receita",
        created_by,
        admin.id,
        "2028-01-02",
    )
    .await?;
    finance::reverse_entry(
        firm.id,
        expense_dec,
        "Estorno da despesa",
        created_by,
        admin.id,
        "2028-01-03",
    )
    .await?;
    finance::reverse_entry(
        firm.id,
        personal_dec,
        "Estorno pessoal",
        created_by,
        admin.id,
        "2028-01-04",
    )
    .await?;
    finance_books::save_budget(
        firm.id,
        2027,
        &[(revenue, 12, 200), (expense, 12, 0)],
        created_by,
        admin.id,
    )
    .await?;

    let cash_2027 = finance_books::budget_lines(firm.id, 2027).await?;
    let dec_revenue = cash_2027
        .iter()
        .find(|line| line.category_id == revenue && line.month == 12)
        .unwrap();
    assert_eq!(dec_revenue.actual_cents, "300");
    assert_eq!(dec_revenue.variance_cents, "100");
    assert_eq!(dec_revenue.variance_bps.as_deref(), Some("5000"));
    let dec_expense = cash_2027
        .iter()
        .find(|line| line.category_id == expense && line.month == 12)
        .unwrap();
    assert_eq!(dec_expense.actual_cents, "200");
    assert_eq!(dec_expense.variance_bps, None);
    let march_only = cash_2027
        .iter()
        .find(|line| line.category_id == revenue && line.month == 3)
        .unwrap();
    assert_eq!(march_only.id, 0);
    assert_eq!(march_only.planned_cents, "0");
    assert_eq!(march_only.actual_cents, "400");

    let cash_2028 = finance_books::budget_lines(firm.id, 2028).await?;
    assert_eq!(
        cash_2028
            .iter()
            .find(|line| line.category_id == revenue && line.month == 1)
            .unwrap()
            .actual_cents,
        "-300"
    );
    assert_eq!(
        cash_2028
            .iter()
            .find(|line| line.category_id == expense && line.month == 1)
            .unwrap()
            .actual_cents,
        "-200"
    );
    assert_eq!(
        finance_books::personal_expenses(firm.id, 2027)
            .await?
            .parse::<i64>()
            .unwrap()
            + finance_books::personal_expenses(firm.id, 2028)
                .await?
                .parse::<i64>()
                .unwrap(),
        0
    );

    query!("UPDATE firms SET legal_form='sociedade',tax_regime='simples_nacional',revenue_recognition='competencia' WHERE id={firm.id}")
        .update()
        .await?;
    let accrual = finance_books::budget_lines(firm.id, 2027).await?;
    assert_eq!(
        accrual
            .iter()
            .find(|line| line.category_id == revenue && line.month == 12)
            .unwrap()
            .actual_cents,
        "300"
    );
    assert_eq!(
        accrual
            .iter()
            .find(|line| line.category_id == expense && line.month == 12)
            .unwrap()
            .actual_cents,
        "200"
    );
    let accrual_2028 = finance_books::budget_lines(firm.id, 2028).await?;
    assert_eq!(
        accrual_2028
            .iter()
            .find(|line| line.category_id == revenue && line.month == 1)
            .unwrap()
            .actual_cents,
        "-300"
    );
    assert_eq!(
        accrual_2028
            .iter()
            .find(|line| line.category_id == expense && line.month == 1)
            .unwrap()
            .actual_cents,
        "-200"
    );
    assert_eq!(finance_books::personal_expenses(firm.id, 2027).await?, "90");
    assert_eq!(finance_books::personal_expenses(firm.id, 2028).await?, "-90");
    query!("UPDATE firms SET revenue_recognition='caixa' WHERE id={firm.id}")
        .update()
        .await?;
    let csv = finance_books::accountant_csv(firm.id, admin.id, "budget_actual", "2027-12", "2028-01").await?;
    assert!(
        csv.lines()
            .any(|line| line.starts_with("2028,") && line.contains(",1,0,-300,-300,"))
    );
    Ok(())
}

#[laravel::test]
async fn budget_actual_follows_recognition_and_excludes_personal_transfers_and_third_party_passives(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let bank = account(firm.id, &admin, "Books test").await?;
    let second_bank = account(firm.id, &admin, "Books transfer").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let third_party = category(firm.id, "valores_terceiros").await?;
    let personal = category(firm.id, "despesa_pessoal").await?;
    let practice_expense = category(firm.id, "software").await?;
    let transfer_category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND nature='transferencia'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let revenue_entry = entry(
        firm.id,
        &admin,
        bank,
        revenue,
        "entrada",
        "2027-02-15",
        "2027-01-01",
        10_000,
        "Receita",
        None,
        None,
    )
    .await?;
    let created_by = member_id(firm.id, admin.id).await?;
    let passivo_description = laravel::crypt::encrypt_string("Passivo")?;
    query!("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by)
        VALUES({firm.id},{bank},{third_party},5000,'entrada','2027-02-15','2027-01-01',{passivo_description},{created_by})")
        .insert().await?;
    finance::transfer(
        firm.id,
        finance::NewTransfer {
            from_account: bank,
            to_account: second_bank,
            amount_cents: 3_000,
            occurred_on: "2027-02-15",
            competence_month: "2027-01-01",
            description: "Transferência",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}").update().await?;
    entry(
        firm.id,
        &admin,
        bank,
        practice_expense,
        "saida",
        "2027-02-15",
        "2027-01-01",
        8_000,
        "Despesa profissional",
        None,
        None,
    )
    .await?;
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}").update().await?;
    entry(
        firm.id,
        &admin,
        bank,
        personal,
        "saida",
        "2027-02-15",
        "2027-01-01",
        7_000,
        "Pessoal",
        None,
        None,
    )
    .await?;
    query!("UPDATE firms SET legal_form='sociedade',tax_regime='simples_nacional',revenue_recognition='caixa' WHERE id={firm.id}").update().await?;
    let budget_id = finance_books::save_budget(
        firm.id,
        2027,
        &[
            (revenue, 1, 0),
            (revenue, 2, 0),
            (practice_expense, 1, 0),
            (practice_expense, 2, 0),
        ],
        member_id(firm.id, admin.id).await?,
        admin.id,
    )
    .await?;
    for excluded_category in [transfer_category, third_party, personal] {
        query!("INSERT INTO finance_budget_lines(firm_id,budget_id,category_id,month,planned_cents) VALUES ({firm.id},{budget_id},{excluded_category},1,0)")
            .insert().await?;
    }
    let cash = finance_books::budget_lines(firm.id, 2027).await?;
    assert_eq!(
        cash.iter()
            .find(|row| row.category_id == revenue && row.month == 1)
            .unwrap()
            .actual_cents,
        "0"
    );
    assert_eq!(
        cash.iter()
            .find(|row| row.category_id == revenue && row.month == 2)
            .unwrap()
            .actual_cents,
        "10000"
    );
    assert_eq!(
        cash.iter()
            .find(|row| row.category_id == practice_expense && row.month == 2)
            .unwrap()
            .actual_cents,
        "8000"
    );
    assert!(
        cash.iter()
            .filter(|row| [transfer_category, third_party, personal].contains(&row.category_id))
            .all(|row| row.actual_cents == "0")
    );
    query!("UPDATE firms SET revenue_recognition='competencia' WHERE id={firm.id}")
        .update()
        .await?;
    let accrual = finance_books::budget_lines(firm.id, 2027).await?;
    assert_eq!(
        accrual
            .iter()
            .find(|row| row.category_id == revenue && row.month == 1)
            .unwrap()
            .actual_cents,
        "10000"
    );
    assert_eq!(
        accrual
            .iter()
            .find(|row| row.category_id == practice_expense && row.month == 1)
            .unwrap()
            .actual_cents,
        "8000"
    );
    assert_eq!(
        accrual
            .iter()
            .find(|row| row.category_id == revenue && row.month == 2)
            .unwrap()
            .actual_cents,
        "0"
    );
    assert!(
        accrual
            .iter()
            .filter(|row| [transfer_category, third_party, personal].contains(&row.category_id))
            .all(|row| row.actual_cents == "0")
    );
    assert!(revenue_entry > 0);
    Ok(())
}

#[laravel::test]
async fn withholding_report_matches_issued_invoice_and_omits_cancelled_invoice(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let client = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",is_company:true,status:"active",name:"Pagador PJ" }).await?;
    let legal_case =
        create!(LegalCase::factory() { firm_id:firm.id,contact_id:Some(client.id),title:"Livro fiscal" }).await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm.id}")
        .update()
        .await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let first = issue_invoice(
        firm.id,
        &admin,
        client.id,
        legal_case.id,
        revenue,
        "2027-03-05",
        1_000_000,
    )
    .await?;
    let second = issue_invoice(
        firm.id,
        &admin,
        client.id,
        legal_case.id,
        revenue,
        "2027-03-08",
        500_000,
    )
    .await?;
    let cancelled = issue_invoice(
        firm.id,
        &admin,
        client.id,
        legal_case.id,
        revenue,
        "2027-03-12",
        1_000_000,
    )
    .await?;
    invoicing::cancel(firm.id, cancelled, "Cancelada em teste", admin.id).await?;
    let report = finance_books::books_report(firm.id, admin.id, "2027-03", "2027-03").await?;
    assert_eq!(report.withholding.len(), 2);
    assert_eq!(report.withholding_totals.len(), 1);
    let invoice = query!("SELECT invoice_number,irrf_cents+csrf_cents+iss_cents AS total FROM invoices WHERE firm_id={firm.id} AND id={first}")
        .select_one_as::<(String,i64)>().await?.unwrap();
    assert_eq!(report.withholding[0].invoice_number, invoice.0);
    assert_eq!(report.withholding[0].total_cents, invoice.1.to_string());
    assert!(
        report
            .withholding
            .iter()
            .all(|row| row.payer_id == client.id && row.payer_document_masked == "não informado")
    );
    let invoice_totals: i64 = query!(
        "SELECT sum(irrf_cents+csrf_cents+iss_cents) FROM invoices WHERE firm_id={firm.id} AND id IN ({first},{second})"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    assert_eq!(report.withholding_totals[0].total_cents, invoice_totals.to_string());
    Ok(())
}

#[laravel::test]
async fn accrual_books_include_unpaid_invoices_and_payables_without_settlement_movements(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let client = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",is_company:true,status:"active",name:"Cliente competência" }).await?;
    let legal_case =
        create!(LegalCase::factory() { firm_id:firm.id,contact_id:Some(client.id),title:"Competência" }).await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm.id}")
        .update()
        .await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let invoice_id = issue_invoice(firm.id, &admin, client.id, legal_case.id, revenue, "2027-02-10", 50_000).await?;
    let invoice = query!(
        "SELECT receivable_title_id,net_cents,gross_cents FROM invoices WHERE firm_id={firm.id} AND id={invoice_id}"
    )
    .select_one_as::<(i64, i64, i64)>()
    .await?
    .unwrap();
    let payable = finance::create_titles(
        firm.id,
        finance::NewTitle {
            kind: "pagar",
            category_id: category(firm.id, "software").await?,
            default_account_id: None,
            contact_id: None,
            legal_case_id: None,
            description: "Serviço a pagar",
            document_number: Some("PAY-1"),
            issued_on: "2027-02-12",
            due_on: "2027-03-01",
            competence_month: "2027-02-01",
            amount_cents: 30_000,
            installments: 1,
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?
    .remove(0);
    let before = finance_books::books_report(firm.id, admin.id, "2027-02", "2027-02").await?;
    assert!(before.cash_basis.is_empty());
    assert_eq!(
        before
            .accrual_basis
            .iter()
            .find(|row| row.direction == "entrada")
            .unwrap()
            .total_cents,
        invoice.2.to_string()
    );
    assert_eq!(
        before
            .accrual_basis
            .iter()
            .find(|row| row.direction == "saida")
            .unwrap()
            .total_cents,
        "30000"
    );
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={payable}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );

    let bank = account(firm.id, &admin, "Baixa de competência").await?;
    finance::settle_title(
        firm.id,
        invoice.0,
        finance::NewSettlement {
            account_id: bank,
            principal_cents: invoice.1,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-15",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let after = finance_books::books_report(firm.id, admin.id, "2027-02", "2027-02").await?;
    assert_eq!(
        before
            .accrual_basis
            .iter()
            .map(|row| (&row.month, &row.direction, &row.total_cents))
            .collect::<Vec<_>>(),
        after
            .accrual_basis
            .iter()
            .map(|row| (&row.month, &row.direction, &row.total_cents))
            .collect::<Vec<_>>()
    );
    assert!(
        finance_books::books_report(firm.id, admin.id, "2027-03", "2027-03")
            .await?
            .cash_basis
            .iter()
            .any(|row| row.direction == "entrada")
    );
    Ok(())
}

#[laravel::test]
async fn autonomo_book_splits_pf_pj_and_excludes_personal_spending(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}").update().await?;
    let person = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",is_company:false,status:"active",name:"Pagador PF" }).await?;
    let company = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",is_company:true,status:"active",name:"Pagador PJ" }).await?;
    let no_document = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",is_company:false,status:"active",name:"Pagador sem documento" }).await?;
    finance_books::update_client_retention(firm.id, person.id, None, Some("12345678901"), admin.id).await?;
    finance_books::update_client_retention(firm.id, company.id, None, Some("12345678000199"), admin.id).await?;
    let bank = account(firm.id, &admin, "Caixa PF").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let expense_category = category(firm.id, "software").await?;
    let personal_category = category(firm.id, "despesa_pessoal").await?;
    let pf_receipt = entry(
        firm.id,
        &admin,
        bank,
        revenue,
        "entrada",
        "2027-04-03",
        "2027-04-01",
        20_000,
        "Receita PF",
        Some(person.id),
        None,
    )
    .await?;
    entry(
        firm.id,
        &admin,
        bank,
        revenue,
        "entrada",
        "2027-04-04",
        "2027-04-01",
        30_000,
        "Receita PJ",
        Some(company.id),
        None,
    )
    .await?;
    entry(
        firm.id,
        &admin,
        bank,
        revenue,
        "entrada",
        "2027-04-07",
        "2027-04-01",
        12_000,
        "Receita sem vínculo",
        None,
        None,
    )
    .await?;
    entry(
        firm.id,
        &admin,
        bank,
        revenue,
        "entrada",
        "2027-04-08",
        "2027-04-01",
        13_000,
        "Receita sem documento",
        Some(no_document.id),
        None,
    )
    .await?;
    finance::reverse_entry(
        firm.id,
        pf_receipt,
        "Estorno de recebimento PF",
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-04-09",
    )
    .await?;
    let practice_expense = entry(
        firm.id,
        &admin,
        bank,
        expense_category,
        "saida",
        "2027-04-05",
        "2027-04-01",
        5_000,
        "Despesa de prática",
        None,
        None,
    )
    .await?;
    finance::reverse_entry(
        firm.id,
        practice_expense,
        "Estorno de despesa profissional",
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-04-10",
    )
    .await?;
    let personal_entry = entry(
        firm.id,
        &admin,
        bank,
        personal_category,
        "saida",
        "2027-04-06",
        "2027-04-01",
        9_999,
        "Despesa pessoal",
        None,
        None,
    )
    .await?;
    finance::reverse_entry(
        firm.id,
        personal_entry,
        "Estorno de despesa pessoal",
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-04-11",
    )
    .await?;
    let report = finance_books::books_report(firm.id, admin.id, "2027-04", "2027-04").await?;
    assert_eq!(report.recognition, "caixa");
    assert!(report.cash_basis.is_empty());
    assert!(report.accrual_basis.is_empty());
    assert_eq!(report.personal_expenses_cents, "0");
    assert!(
        report
            .autonomo
            .iter()
            .any(|row| row.payer_type == "PF" && row.total_cents == "20000")
    );
    assert!(
        report
            .autonomo
            .iter()
            .any(|row| row.payer_type == "PF" && row.direction == "saida" && row.total_cents == "-20000")
    );
    assert!(
        report
            .autonomo
            .iter()
            .any(|row| row.payer_type == "PJ" && row.total_cents == "30000")
    );
    assert!(
        report
            .autonomo
            .iter()
            .any(|row| row.direction == "saida" && row.total_cents == "5000")
    );
    assert!(
        report
            .autonomo
            .iter()
            .any(|row| row.payer_type == "—" && row.direction == "entrada" && row.total_cents == "-5000")
    );
    assert!(
        report.autonomo.iter().any(|row| row.payer_type == "Não classificado"
            && row.direction == "entrada"
            && row.total_cents == "25000")
    );
    assert!(report.autonomo.iter().all(|row| row.total_cents != "9999"));
    assert!(report.autonomo_year_summary.iter().any(|row| row.month == "2027"));
    Ok(())
}

#[laravel::test]
async fn accountant_csvs_escape_text_mask_sealed_cases_and_require_admin(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = setup(&app).await?;
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let bank = account(firm.id, &admin, "Export account").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let case = create!(LegalCase::factory() { firm_id:firm.id,title:"Caso confidencial" }).await?;
    query!("UPDATE legal_cases SET is_sealed=true,case_number='0001234-56.2027.8.26.0000' WHERE firm_id={firm.id} AND id={case.id}").update().await?;
    let original_entry = entry(
        firm.id,
        &admin,
        bank,
        revenue,
        "entrada",
        "2027-04-01",
        "2027-04-01",
        100,
        "=SUM(1,1)",
        None,
        Some(case.id),
    )
    .await?;
    let reversal_entry = finance::reverse_entry(
        firm.id,
        original_entry,
        "Reversão teste exportação",
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-04-02",
    )
    .await?;
    finance::create_titles(
        firm.id,
        finance::NewTitle {
            kind: "receber",
            category_id: revenue,
            default_account_id: None,
            contact_id: None,
            legal_case_id: Some(case.id),
            description: "=TITLESECRET(1,1)",
            document_number: Some("DOC-SEALED"),
            issued_on: "2027-04-01",
            due_on: "2027-04-30",
            competence_month: "2027-04-01",
            amount_cents: 100,
            installments: 1,
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let ledger = finance_books::accountant_csv(firm.id, admin.id, "ledger", "2027-04", "2027-04").await?;
    assert!(ledger.contains("Processo restrito"));
    assert!(ledger.starts_with("id,conta_id,estorna_lancamento_id,"));
    let reversal_line = ledger
        .lines()
        .find(|line| line.starts_with(&format!("{reversal_entry},{bank},{original_entry},")))
        .unwrap();
    let original_entry_text = original_entry.to_string();
    assert_eq!(reversal_line.split(',').nth(2), Some(original_entry_text.as_str()));
    assert!(!ledger.contains("0001234-56"));
    assert!(!ledger.contains("=SUM"));
    assert_eq!(finance_books::csv_text("=1+1"), "\"'=1+1\"");
    let titles = finance_books::accountant_csv(firm.id, admin.id, "titles", "2027-04", "2027-04").await?;
    assert!(titles.contains("Processo restrito"));
    assert!(!titles.contains("DOC-SEALED"));
    assert!(!titles.contains("=TITLESECRET"));
    let accounts = finance_books::accountant_csv(firm.id, admin.id, "accounts", "2027-04", "2027-04").await?;
    let ledger_fields = ledger.lines().nth(1).unwrap().split(',').collect::<Vec<_>>();
    let account_fields = accounts.lines().nth(1).unwrap().split(',').collect::<Vec<_>>();
    assert_eq!(ledger_fields[1], account_fields[0]);
    assert_eq!(account_fields[7], "100");
    assert_eq!(account_fields[8], "100");
    assert!(
        finance_books::accountant_csv(firm.id, admin.id, "budget_actual", "2027-04", "2027-04")
            .await?
            .starts_with("ano,base_reconhecimento,categoria,mes,")
    );
    for kind in [
        "accounts",
        "categories",
        "titles",
        "settlements",
        "invoices",
        "withholding",
        "expenses",
        "budget_actual",
        "third_party_subledger",
        "readme",
    ] {
        assert!(
            !finance_books::accountant_csv(firm.id, admin.id, kind, "2027-04", "2027-04")
                .await?
                .is_empty()
        );
    }
    let (other, _) = foreign_firm(&firm, &admin).await?;
    let foreign_account = account(other, &admin, "Foreign export account").await?;
    entry(
        other,
        &admin,
        foreign_account,
        category(other, "honorarios_contratuais").await?,
        "entrada",
        "2027-04-02",
        "2027-04-01",
        999,
        "FOREIGN-FIRM-SECRET",
        None,
        None,
    )
    .await?;
    let response = app
        .get("/erp/financeiro/exportacao/arquivos/ledger?from=2027-04&until=2027-04")
        .acting_as(&admin)
        .await;
    response
        .assert_ok()
        .assert_header_contains("content-disposition", "attachment")
        .assert_header("cache-control", "private, no-store");
    assert!(!response.text().contains("FOREIGN-FIRM-SECRET"));
    let export_audit = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.accountant_export.downloaded' ORDER BY id DESC LIMIT 1")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(
        export_audit,
        json!({"kind":"accountant_export","file":"ledger","from":"2027-04","until":"2027-04"})
    );
    let legacy_response = app
        .get("/erp/financeiro/livro-caixa.csv?from=2027-04&until=2027-04")
        .acting_as(&admin)
        .await;
    legacy_response
        .assert_ok()
        .assert_header_contains("content-disposition", "attachment")
        .assert_header("cache-control", "private, no-store");
    let legacy_audit = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.accountant_export.downloaded' ORDER BY id DESC LIMIT 1")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(
        legacy_audit,
        json!({"kind":"accountant_export","file":"legacy_book","from":"2027-04","until":"2027-04"})
    );
    app.get("/erp/financeiro/exportacao")
        .acting_as(&admin)
        .await
        .assert_ok();
    grant_permission(firm.id, collaborator.id, "finance.view").await?;
    app.get("/erp/financeiro/exportacao")
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    app.get("/erp/financeiro/exportacao/arquivos/ledger?from=2027-04&until=2027-04")
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    app.get("/erp/financeiro/livro-caixa.csv?from=2027-04&until=2027-04")
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn tax_proceeding_and_financial_retention_block_recent_receipt_deletion(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let client =
        create!(Contact::factory() { firm_id:firm.id,contact_type:"client",status:"active",name:"Cliente despesa" })
            .await?;
    let legal_case =
        create!(LegalCase::factory() { firm_id:firm.id,contact_id:Some(client.id),title:"Despesa" }).await?;
    let time_entry = approved_time_entry(firm.id, &admin, legal_case.id, 10_000).await?;
    let invoice_draft = invoicing::create_draft(
        firm.id,
        client.id,
        &[time_entry],
        "2027-04-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let expense = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-01",
            amount_cents: 1000,
            category_id: category(firm.id, "custas_adiantadas").await?,
            description: "Custas",
            supplier: None,
            reimbursable: false,
            funding_state: "paga_pelo_cliente",
            paid_on: None,
            payment_account_id: None,
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let fresh = stored_receipt(firm.id, expense, 0).await?;
    let old = stored_receipt(firm.id, expense, 25).await?;
    let expired = stored_receipt(firm.id, expense, 100_000).await?;
    finance_books::set_tax_proceeding(firm.id, true, Some("Fiscalização em curso"), admin.id).await?;
    assert!(case_expenses::delete_receipt(firm.id, fresh, admin.id).await.is_err());
    assert!(case_expenses::delete_receipt(firm.id, expired, admin.id).await.is_err());
    assert!(invoicing::delete_draft(firm.id, invoice_draft, admin.id).await.is_err());
    let draft_item = query!(
        "SELECT id FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={invoice_draft} ORDER BY id LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    app.delete(format!(
        "/erp/financeiro/faturamento/{invoice_draft}/itens/{draft_item}"
    ))
    .acting_as(&admin)
    .await
    .assert_status(500);
    let open_audit = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.retention.tax_proceeding_updated' ORDER BY id DESC LIMIT 1")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(
        open_audit,
        json!({"kind":"tax_proceeding","open":true,"note_recorded":true})
    );
    let stored_note = query!("SELECT finance_tax_proceeding_note_encrypted FROM firms WHERE id={firm.id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!stored_note.contains("Fiscalização em curso"));
    finance_books::rotate_encrypted_fields().await?;
    finance_books::set_tax_proceeding(firm.id, false, None, admin.id).await?;
    assert!(case_expenses::delete_receipt(firm.id, old, admin.id).await.is_err());
    invoicing::delete_draft(firm.id, invoice_draft, admin.id).await?;
    assert!(case_expenses::delete_receipt(firm.id, fresh, admin.id).await.is_err());
    case_expenses::delete_receipt(firm.id, expired, admin.id).await?;
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_receipts WHERE firm_id={firm.id} AND expense_id={expense}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    let receipt_audit = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.expense.receipt_deleted' AND subject_id={expired}")
        .scalar::<serde_json::Value>()
        .await?
        .unwrap();
    assert_eq!(receipt_audit, json!({"kind":"receipt","expense_id":expense}));
    assert_eq!(finance_books::tax_proceeding(firm.id).await?, (false, None));
    let audit=query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.retention.tax_proceeding_updated' ORDER BY id DESC LIMIT 1")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(
        audit,
        json!({"kind":"tax_proceeding","open":false,"note_recorded":false})
    );
    Ok(())
}

#[laravel::test]
async fn reimbursement_and_billing_extend_receipt_deletion_cutoff(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let client = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "client",
        status: "active",
        name: "Cliente com comprovantes retidos",
    })
    .await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(client.id),
        title: "Caso com comprovantes retidos",
    })
    .await?;
    let member_id = member_id(firm.id, admin.id).await?;
    let expense_category = category(firm.id, "custas_adiantadas").await?;
    let reimbursement_expense = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2015-01-01",
            amount_cents: 1000,
            category_id: expense_category,
            description: "Despesa reembolsada",
            supplier: None,
            reimbursable: false,
            funding_state: "paga_pelo_cliente",
            paid_on: None,
            payment_account_id: None,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let reimbursement_receipt = stored_receipt(firm.id, reimbursement_expense, 100_000).await?;
    let bank = account(firm.id, &admin, "Conta de reembolso-retencao").await?;
    case_expenses::opponent_reimbursement(
        firm.id,
        reimbursement_expense,
        bank,
        1000,
        "2027-05-01",
        member_id,
        admin.id,
    )
    .await?;
    let reimbursement_error = case_expenses::delete_receipt(firm.id, reimbursement_receipt, admin.id)
        .await
        .unwrap_err();
    assert_eq!(reimbursement_error.status(), 422);
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_receipts WHERE firm_id={firm.id} AND id={reimbursement_receipt}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );

    let billing_expense = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2015-01-02",
            amount_cents: 2000,
            category_id: expense_category,
            description: "Despesa faturada",
            supplier: None,
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2015-01-02"),
            payment_account_id: None,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let billing_receipt = stored_receipt(firm.id, billing_expense, 100_000).await?;
    let draft = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[],
        &[billing_expense],
        "2027-05-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    invoicing::emit(
        firm.id,
        draft,
        category(firm.id, "honorarios_contratuais").await?,
        "2027-12-31",
        "2027-05-02",
        admin.id,
    )
    .await?;
    let billing_error = case_expenses::delete_receipt(firm.id, billing_receipt, admin.id)
        .await
        .unwrap_err();
    assert_eq!(billing_error.status(), 422);
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_receipts WHERE firm_id={firm.id} AND id={billing_receipt}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    Ok(())
}

#[laravel::test]
async fn concurrent_tax_hold_is_seen_before_receipt_deletion(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let client = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",status:"active",name:"Cliente hold concorrente" }).await?;
    let legal_case =
        create!(LegalCase::factory() { firm_id:firm.id,contact_id:Some(client.id),title:"Despesa sob hold" }).await?;
    let expense = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-01",
            amount_cents: 1000,
            category_id: category(firm.id, "custas_adiantadas").await?,
            description: "Comprovante recente",
            supplier: None,
            reimbursable: false,
            funding_state: "paga_pelo_cliente",
            paid_on: None,
            payment_account_id: None,
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let receipt = stored_receipt(firm.id, expense, 100_000).await?;
    let firm_id = firm.id;
    let user_id = admin.id;
    let hold = async move {
        laravel::db::transaction(async |tx| {
            tx.query("UPDATE firms SET finance_tax_proceeding_open=true,finance_tax_proceeding_note_encrypted='encrypted-test-note' WHERE id=$1")
                .bind(firm_id).update().await?;
            tx.query("SELECT pg_sleep(0.15)").statement().await?;
            Ok(())
        }).await
    };
    let delete = async move {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        case_expenses::delete_receipt(firm_id, receipt, user_id).await
    };
    let (hold_result, delete_result) = tokio::join!(hold, delete);
    hold_result?;
    assert!(delete_result.is_err());
    Ok(())
}

#[laravel::test]
async fn receipt_storage_deletion_outbox_retries_pending_objects(app: Application) -> laravel::Result<()> {
    let (firm, _, _) = setup(&app).await?;
    let disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let key = format!("case-expenses/{}/retry/orphan.pdf", firm.id);
    disk.put(&key, "%PDF-1.7\nretry\n%%EOF").await?;
    query!("INSERT INTO case_expense_receipt_deletion_outbox(firm_id,storage_key) VALUES ({firm.id},{key})")
        .insert()
        .await?;
    assert_eq!(case_expenses::retry_receipt_storage_deletions().await?, 1);
    disk.assert_missing(&key).await;
    assert_eq!(
        query!(
            "SELECT count(*) FROM case_expense_receipt_deletion_outbox WHERE firm_id={firm.id} AND storage_key={key}"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    Ok(())
}

#[laravel::test]
async fn receipt_deletion_blocks_paid_evidence_and_hides_sealed_or_foreign_cases(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, collaborator) = setup(&app).await?;
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let client =
        create!(Contact::factory() { firm_id:firm.id,contact_type:"client",status:"active",name:"Cliente recibo" })
            .await?;
    let legal_case =
        create!(LegalCase::factory() { firm_id:firm.id,contact_id:Some(client.id),title:"Caso visível" }).await?;
    let bank = account(firm.id, &admin, "Conta paga").await?;
    let expense = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-01",
            amount_cents: 1000,
            category_id: category(firm.id, "custas_adiantadas").await?,
            description: "Despesa paga",
            supplier: None,
            reimbursable: false,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-04-01"),
            payment_account_id: Some(bank),
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let paid_receipt = stored_receipt(firm.id, expense, 0).await?;
    assert!(
        case_expenses::delete_receipt(firm.id, paid_receipt, admin.id)
            .await
            .is_err()
    );

    let hidden_case = create!(LegalCase::factory() { firm_id:firm.id,title:"Caso sigiloso" }).await?;
    query!("UPDATE legal_cases SET is_sealed=true,strict_seal=true WHERE firm_id={firm.id} AND id={hidden_case.id}")
        .update()
        .await?;
    let hidden_expense = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: hidden_case.id,
            incurred_on: "2027-04-01",
            amount_cents: 1000,
            category_id: category(firm.id, "custas_adiantadas").await?,
            description: "Despesa restrita",
            supplier: None,
            reimbursable: false,
            funding_state: "paga_pelo_cliente",
            paid_on: None,
            payment_account_id: None,
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let hidden_receipt = stored_receipt(firm.id, hidden_expense, 0).await?;
    grant_permission(firm.id, collaborator.id, "finance.manage").await?;
    app.delete(format!("/erp/financeiro/comprovantes/{hidden_receipt}"))
        .acting_as(&collaborator)
        .await
        .assert_not_found();

    let (other, other_member) = foreign_firm(&firm, &admin).await?;
    let other_client =
        create!(Contact::factory() { firm_id:other,contact_type:"client",status:"active",name:"Cliente externo" })
            .await?;
    let other_case =
        create!(LegalCase::factory() { firm_id:other,contact_id:Some(other_client.id),title:"Outro escritório" })
            .await?;
    let foreign_expense = case_expenses::create(
        other,
        case_expenses::NewExpense {
            legal_case_id: other_case.id,
            incurred_on: "2027-04-01",
            amount_cents: 1000,
            category_id: category(other, "custas_adiantadas").await?,
            description: "Outra despesa",
            supplier: None,
            reimbursable: false,
            funding_state: "paga_pelo_cliente",
            paid_on: None,
            payment_account_id: None,
            created_by: other_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let foreign_receipt = stored_receipt(other, foreign_expense, 0).await?;
    app.delete(format!("/erp/financeiro/comprovantes/{foreign_receipt}"))
        .acting_as(&admin)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn client_retention_uses_the_later_basis_and_has_an_audited_write_path(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = setup(&app).await?;
    let first = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",is_company:false,status:"active",name:"Cliente atividade" }).await?;
    let second = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",is_company:true,status:"active",name:"Cliente mandato" }).await?;
    finance_books::update_client_retention(firm.id, first.id, Some("2025-01-01"), Some("12345678901"), admin.id)
        .await?;
    finance_books::update_client_retention(firm.id, second.id, Some("2026-08-15"), Some("12345678000199"), admin.id)
        .await?;
    let bank = account(firm.id, &admin, "Retenção clientes").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    entry(
        firm.id,
        &admin,
        bank,
        revenue,
        "entrada",
        "2026-07-20",
        "2026-07-01",
        1000,
        "Pagamento direto",
        Some(first.id),
        None,
    )
    .await?;
    entry(
        firm.id,
        &admin,
        bank,
        revenue,
        "entrada",
        "2024-03-01",
        "2024-03-01",
        1000,
        "Pagamento direto",
        Some(second.id),
        None,
    )
    .await?;
    let invoice_case =
        create!(LegalCase::factory() { firm_id:firm.id,contact_id:Some(first.id),title:"Fatura cancelada" }).await?;
    let cancelled_invoice =
        issue_invoice(firm.id, &admin, first.id, invoice_case.id, revenue, "2027-07-20", 1000).await?;
    invoicing::cancel(
        firm.id,
        cancelled_invoice,
        "Cancelamento para regra de retenção",
        admin.id,
    )
    .await?;
    let clients = finance_books::retention_clients(firm.id).await?;
    let first_row = clients.iter().find(|client| client.contact_id == first.id).unwrap();
    assert_eq!(first_row.last_billing_or_payment_on.as_deref(), Some("2027-07-20"));
    assert_eq!(first_row.retention_ends_on.as_deref(), Some("2033-01-01"));
    assert_eq!(first_row.tax_document_masked.as_deref(), Some("••••8901"));
    let second_row = clients.iter().find(|client| client.contact_id == second.id).unwrap();
    assert_eq!(second_row.last_billing_or_payment_on.as_deref(), Some("2024-03-01"));
    assert_eq!(second_row.retention_ends_on.as_deref(), Some("2031-08-15"));
    let encrypted_document =
        query!("SELECT tax_document_encrypted FROM contacts WHERE firm_id={firm.id} AND id={first.id}")
            .scalar::<String>()
            .await?
            .unwrap();
    assert!(!encrypted_document.contains("12345678901"));
    let metadata = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.retention.client_updated' AND subject_id={first.id}")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(metadata, json!({"kind":"client_retention"}));
    app.post(format!("/erp/financeiro/retencao/clientes/{}", first.id))
        .acting_as(&admin)
        .json(json!({"contract_mandate_ended_on":"2025-02-01","tax_document":""}))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT contract_mandate_ended_on::text FROM contacts WHERE firm_id={firm.id} AND id={first.id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("2025-02-01")
    );
    grant_permission(firm.id, collaborator.id, "finance.view").await?;
    app.post(format!("/erp/financeiro/retencao/clientes/{}", first.id))
        .acting_as(&collaborator)
        .json(json!({"contract_mandate_ended_on":"2025-02-01"}))
        .await
        .assert_forbidden();
    let (other, _) = foreign_firm(&firm, &admin).await?;
    let foreign_contact =
        create!(Contact::factory() { firm_id:other,contact_type:"client",status:"active",name:"Outro cliente" })
            .await?;
    app.post(format!("/erp/financeiro/retencao/clientes/{}", foreign_contact.id))
        .acting_as(&admin)
        .json(json!({"contract_mandate_ended_on":"2025-02-01"}))
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn budget_ids_are_firm_scoped_and_finance_permissions_are_enforced(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = setup(&app).await?;
    let (other, other_member) = foreign_firm(&firm, &admin).await?;
    let foreign_category = category(other, "aluguel").await?;
    let foreign_budget =
        finance_books::save_budget(other, 2027, &[(foreign_category, 1, 50)], other_member, admin.id).await?;
    let foreign_line =
        query!("SELECT id FROM finance_budget_lines WHERE firm_id={other} AND budget_id={foreign_budget}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let local_category = category(firm.id, "aluguel").await?;
    let local_budget = finance_books::save_budget(
        firm.id,
        2027,
        &[(local_category, 1, 50)],
        member_id(firm.id, admin.id).await?,
        admin.id,
    )
    .await?;
    app.get(format!("/erp/financeiro/orcamento?id={foreign_budget}"))
        .acting_as(&admin)
        .await
        .assert_not_found();
    app.post("/erp/financeiro/orcamento").acting_as(&admin).json(json!({"budget_id":local_budget,"year":2027,"lines":[{"line_id":foreign_line,"category_id":local_category,"month":1,"planned_cents":"50"}]})).await.assert_not_found();
    app.post("/erp/financeiro/orcamento").acting_as(&admin).json(json!({"budget_id":local_budget,"year":2027,"lines":[{"category_id":foreign_category,"month":1,"planned_cents":"50"}]})).await.assert_not_found();
    app.get("/erp/financeiro/orcamento")
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    grant_permission(firm.id, collaborator.id, "finance.view").await?;
    app.get("/erp/financeiro/orcamento")
        .acting_as(&collaborator)
        .await
        .assert_ok();
    app.post("/erp/financeiro/orcamento")
        .acting_as(&collaborator)
        .json(json!({"year":2027,"lines":[]}))
        .await
        .assert_forbidden();
    app.post("/erp/financeiro/orcamento/copias")
        .acting_as(&collaborator)
        .json(json!({"from_year":2027,"to_year":2028,"adjustment_bps":0}))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn client_funds_are_a_separate_liability_and_masked_in_books_and_accountant_csv(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, collaborator) = setup(&app).await?;
    let client =
        create!(Contact::factory() { firm_id:firm.id,contact_type:"client",status:"active",name:"Cliente subledger" })
            .await?;
    let legal_case =
        create!(LegalCase::factory() { firm_id:firm.id,contact_id:Some(client.id),title:"Caso subledger" }).await?;
    query!("UPDATE legal_cases SET is_sealed=true,strict_seal=true,case_number='0001234-56.2027.8.26.0000' WHERE firm_id={firm.id} AND id={legal_case.id}")
        .update()
        .await?;
    let account_id = finance::create_account(
        firm.id,
        finance::NewAccount {
            kind: "transitoria_terceiros",
            name: "Transitória de clientes",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-01-01",
            audit_user_id: admin.id,
        },
    )
    .await?;
    client_funds::create_receipt(
        firm.id,
        client_funds::NewReceipt {
            contact_id: client.id,
            legal_case_id: Some(legal_case.id),
            origin: "levantamento",
            gross_cents: 27_500,
            cleared_on: "2027-05-10",
            description: "Crédito de cliente",
            account_id,
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;

    let report = finance_books::books_report(firm.id, collaborator.id, "2027-05", "2027-05").await?;
    assert_eq!(report.third_party_subledger.len(), 1);
    let liability = &report.third_party_subledger[0];
    assert_eq!(liability.client_name, "Processo restrito");
    assert_eq!(liability.case_reference.as_deref(), Some("Processo restrito"));
    assert_eq!(liability.receipt_count, 1);
    assert_eq!(liability.balance_cents, "27500");
    assert!(
        report
            .cash_book
            .iter()
            .all(|row| row.category_code != "valores_terceiros")
    );
    assert!(report.cash_basis.is_empty());
    assert!(report.accrual_basis.is_empty());
    assert!(report.autonomo.is_empty());

    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}")
        .update()
        .await?;
    let tax_report = finance_books::books_report(firm.id, collaborator.id, "2027-05", "2027-05").await?;
    assert!(tax_report.autonomo.iter().all(|row| row.total_cents != "27500"));
    assert!(
        tax_report
            .autonomo_year_summary
            .iter()
            .all(|row| row.total_cents != "27500")
    );

    let restricted_csv =
        finance_books::accountant_csv(firm.id, collaborator.id, "third_party_subledger", "2027-05", "2027-05").await?;
    assert!(restricted_csv.starts_with("natureza,categoria,cliente,processo,recebimentos_abertos,saldo_centavos\r\n"));
    assert!(
        restricted_csv
            .contains("passivo_terceiros,valores_terceiros,\"Processo restrito\",\"Processo restrito\",1,27500"),
        "{restricted_csv}"
    );
    assert!(!restricted_csv.contains("Cliente subledger"));
    assert!(!restricted_csv.contains("0001234-56"));

    let admin_csv =
        finance_books::accountant_csv(firm.id, admin.id, "third_party_subledger", "2027-05", "2027-05").await?;
    assert!(admin_csv.contains("\"Cliente subledger\",\"Processo restrito\",1,27500"));
    assert!(!admin_csv.contains("0001234-56"));
    Ok(())
}
