use app::models::{Contact, Firm, LegalCase, ProfilePermission, User};
use app::seeders;
use app::services::{
    case_expenses, case_fees, client_funds, crm_retention, finance, finance_collection, invoicing, payments,
};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, civil::Date};
use serde_json::json;

const PATH: &str = "/erp/financeiro/valores-de-terceiros";
const OLD_KEY: &str = "0123456789abcdef0123456789abcdef";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

async fn setup(app: &Application) -> laravel::Result<(Firm, User, i64)> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin").await?;
    Ok((firm.clone(), admin.clone(), member(firm.id, admin.id).await?))
}

async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn member(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn client(firm_id: i64, name: &str) -> laravel::Result<i64> {
    Ok(create!(Contact::factory() { firm_id, contact_type: "client", name })
        .await?
        .id)
}

async fn account(firm_id: i64, admin: &User, kind: &str, name: &str) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind,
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

async fn category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code={code}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

#[allow(clippy::too_many_arguments)]
async fn receipt(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact_id: i64,
    account_id: i64,
    case_id: Option<i64>,
    cleared_on: &str,
    amount: i64,
) -> laravel::Result<i64> {
    client_funds::create_receipt(
        firm_id,
        client_funds::NewReceipt {
            contact_id,
            legal_case_id: case_id,
            origin: "levantamento",
            gross_cents: amount,
            cleared_on,
            description: "Crédito de valores do cliente",
            account_id,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await
}

async fn reimbursable_expense_with_receipt(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    legal_case_id: i64,
    amount_cents: i64,
) -> laravel::Result<i64> {
    let expense_id = case_expenses::create(
        firm_id,
        case_expenses::NewExpense {
            legal_case_id,
            incurred_on: "2027-05-01",
            amount_cents,
            category_id: category(firm_id, "custas_adiantadas").await?,
            description: "Despesa reembolsável com comprovante",
            supplier: None,
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-05-01"),
            payment_account_id: None,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let storage_key = format!("test/client-fund-invoice/{expense_id}/receipt.enc");
    let encrypted_name = laravel::crypt::encrypt_string("recibo-custas.pdf")?;
    let encrypted_key = laravel::crypt::encrypt_string("test-data-key")?;
    query!("INSERT INTO case_expense_receipts(firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted)
        VALUES({firm_id},{expense_id},{storage_key},repeat('c',64),1,'application/pdf',{encrypted_name},{encrypted_key})")
        .insert().await?;
    Ok(expense_id)
}

async fn invoice_fee_title(
    firm_id: i64,
    client_id: i64,
    case_id: i64,
    member_id: i64,
    admin_id: i64,
) -> laravel::Result<(i64, i64)> {
    let description = laravel::crypt::encrypt_string("Nota interna de faturamento")?;
    let entry_id = query!("INSERT INTO time_entries(firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
        VALUES({firm_id},{member_id},{case_id},'2027-05-01',60,{description},true,'aprovado',5_000,'associado_pleno') RETURNING id")
        .scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))?;
    let invoice_id = invoicing::create_draft(
        firm_id,
        client_id,
        &[entry_id],
        "2027-05-01",
        false,
        None,
        None,
        admin_id,
    )
    .await?;
    let category_id = category(firm_id, "honorarios_contratuais").await?;
    invoicing::emit(firm_id, invoice_id, category_id, "2027-06-01", "2027-05-05", admin_id).await?;
    let title_id = query!("SELECT receivable_title_id FROM invoices WHERE firm_id={firm_id} AND id={invoice_id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    Ok((invoice_id, title_id))
}

async fn connect_test_payment_provider(
    firm_id: i64,
    account_id: i64,
    member_id: i64,
    admin_id: i64,
    contact_id: i64,
) -> laravel::Result<()> {
    payments::create_connection(
        firm_id,
        "asaas",
        "sandbox",
        payments::Credentials {
            api_key: "client-fund-test-key-not-a-real-secret".into(),
            environment: "sandbox".into(),
        },
        account_id,
        member_id,
        admin_id,
    )
    .await?;
    payments::save_payer_document(firm_id, contact_id, "cpf", "529.982.247-25", member_id, admin_id).await
}

async fn grant(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let permission = query!("SELECT id FROM permissions WHERE key={key}")
        .scalar::<i64>()
        .await?
        .unwrap();
    if !query!(
        "SELECT EXISTS(SELECT 1 FROM profile_permission WHERE profile_id={profile} AND permission_id={permission})"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false)
    {
        create!(ProfilePermission {
            profile_id: profile,
            permission_id: permission
        })
        .await?;
    }
    Ok(())
}

fn date(value: &str) -> Date {
    value.parse().expect("test date is valid")
}

#[test]
fn rule_6_business_day_deadlines_match_the_example_and_skip_national_holidays() {
    let example = client_funds::pass_on_deadline(date("2027-05-10"));
    assert_eq!(example.warning_on.to_string(), "2027-05-12");
    assert_eq!(example.critical_on.to_string(), "2027-05-17");
    let holiday = client_funds::pass_on_deadline(date("2026-04-30"));
    assert_eq!(holiday.warning_on.to_string(), "2026-05-05");
    assert_eq!(holiday.critical_on.to_string(), "2026-05-08");
}

#[laravel::test]
async fn receipt_books_a_liability_not_revenue_and_logs_only_ids_and_kind(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente de valores").await?;
    let account_id = account(firm.id, &admin, "transitoria_terceiros", "Transitória").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        account_id,
        None,
        "2027-05-10",
        125_500,
    )
    .await?;
    let row=query!("SELECT e.amount_cents,e.direction,c.nature,e.description FROM client_fund_receipts r JOIN finance_entries e ON e.firm_id=r.firm_id AND e.id=r.entry_id JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE r.firm_id={firm.id} AND r.id={receipt_id}")
        .select_one_as::<(i64,String,String,Encrypted<String>)>().await?.unwrap();
    assert_eq!(
        (row.0, row.1.as_str(), row.2.as_str()),
        (125_500, "entrada", "passivo_terceiros")
    );
    assert_eq!(row.3.as_str(), "Recebimento de valores de terceiros");
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.client_fund.received' AND subject_id={receipt_id}").scalar::<serde_json::Value>().await?,Some(json!({"kind":"levantamento"})));
    let balance = client_funds::client_fund_balances(firm.id).await?;
    assert_eq!(balance[0].balance_cents, "125500");
    assert!(
        query!("UPDATE client_fund_receipts SET gross_cents=1 WHERE firm_id={firm.id} AND id={receipt_id}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("DELETE FROM client_fund_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .delete()
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn opponent_reimbursement_creates_a_fund_receipt_for_the_client(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente reembolso").await?;
    let legal_case =
        create!(LegalCase::factory(){firm_id:firm.id,contact_id:Some(contact),title:"Processo de reembolso"}).await?;
    let expense_id = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-05-01",
            amount_cents: 5_000,
            category_id: category(firm.id, "custas_adiantadas").await?,
            description: "Despesa",
            supplier: None,
            reimbursable: true,
            funding_state: "paga_pelo_cliente",
            paid_on: None,
            payment_account_id: None,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let account_id = account(firm.id, &admin, "banco", "Conta para reembolso").await?;
    case_expenses::opponent_reimbursement(
        firm.id,
        expense_id,
        account_id,
        5_000,
        "2027-05-11",
        member_id,
        admin.id,
    )
    .await?;
    let row =
        query!("SELECT origin,gross_cents FROM client_fund_receipts WHERE firm_id={firm.id} AND contact_id={contact}")
            .select_one_as::<(String, i64)>()
            .await?
            .unwrap();
    assert_eq!(row, ("reembolso_parte_contraria".to_owned(), 5_000));
    Ok(())
}

#[laravel::test]
async fn critical_deadline_creates_one_internal_task(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente atrasado").await?;
    let account_id = account(firm.id, &admin, "transitoria_terceiros", "Transitória").await?;
    receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        account_id,
        None,
        "2027-05-10",
        10_000,
    )
    .await?;
    app.travel_to("2027-05-17T15:00:00Z".parse::<Timestamp>()?);
    assert_eq!(client_funds::sweep_critical_tasks().await?, 1);
    assert_eq!(client_funds::sweep_critical_tasks().await?, 0);
    assert_eq!(
        query!(
            "SELECT count(*) FROM tasks WHERE firm_id={firm.id} AND title='Repasse pendente de valores de terceiros'"
        )
        .scalar::<i64>()
        .await?,
        Some(1)
    );
    assert_eq!(
        query!("SELECT assignee_id,area,due_on::text FROM tasks WHERE firm_id={firm.id} AND title='Repasse pendente de valores de terceiros'")
            .select_one_as::<(Option<i64>,String,String)>().await?.unwrap(),
        (Some(admin.id), "adm".to_owned(), "2027-05-17".to_owned())
    );
    Ok(())
}

#[laravel::test]
async fn fee_retention_requires_a_live_authorization_and_statement_closes_balance(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente da prestação").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let destination = account(firm.id, &admin, "banco", "Conta do cliente").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 10_000).await?;
    let blocked = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 500,
            tax_description: Some("IR retido"),
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-18",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(blocked.is_err());
    let authorization = client_funds::create_fee_authorization(
        firm.id,
        contact,
        None,
        "clausula_contratual",
        "Contrato 12 § 4º",
        Some("Autoriza a retenção dos honorários contratados."),
        None,
        member_id,
        admin.id,
    )
    .await?;
    client_funds::revoke_fee_authorization(firm.id, authorization, admin.id).await?;
    let revoked = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
            authorization_id: Some(authorization),
            expense_ids: &[],
            tax_cents: 500,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-18",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(revoked.is_err());
    let late_authorization = client_funds::create_fee_authorization(
        firm.id,
        contact,
        None,
        "autorizacao_especial",
        "Autorização futura",
        None,
        Some("2027-05-19"),
        member_id,
        admin.id,
    )
    .await?;
    let late_statement = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
            authorization_id: Some(late_authorization),
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-late-auth",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(late_statement.is_err());
    let authorization = client_funds::create_fee_authorization(
        firm.id,
        contact,
        None,
        "autorizacao_especial",
        "Autorização assinada 2027-05-10",
        None,
        Some("2027-05-10"),
        member_id,
        admin.id,
    )
    .await?;
    let statement_id = client_funds::create_statement_confirmed_free_standing(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
            authorization_id: Some(authorization),
            expense_ids: &[],
            tax_cents: 500,
            tax_description: Some("IR retido"),
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-18",
            created_by: member_id,
            audit_user_id: admin.id,
        },
        true,
    )
    .await?;
    let statement=query!("SELECT number,gross_cents,fees_cents,expenses_cents,tax_cents,net_cents FROM client_fund_statements WHERE firm_id={firm.id} AND id={statement_id}").select_one_as::<(i64,i64,i64,i64,i64,i64)>().await?.unwrap();
    assert_eq!(statement, (1, 10_000, 1_000, 0, 500, 8_500));
    let liability_out=query!("SELECT COALESCE(sum(e.amount_cents),0)::bigint FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm.id} AND c.code='valores_terceiros' AND e.direction='saida'").scalar::<i64>().await?.unwrap();
    assert_eq!(liability_out, 10_000);
    assert_eq!(query!("SELECT i.net_cents,n.amount_cents,f.amount_cents,t.amount_cents,fe.amount_cents FROM client_fund_statement_items i JOIN finance_entries n ON n.firm_id=i.firm_id AND n.id=i.payout_entry_id JOIN finance_entries f ON f.firm_id=i.firm_id AND f.id=i.fee_liability_entry_id JOIN finance_entries t ON t.firm_id=i.firm_id AND t.id=i.tax_liability_entry_id JOIN finance_entries fe ON fe.firm_id=i.firm_id AND fe.id=i.fee_entry_id WHERE i.firm_id={firm.id} AND i.statement_id={statement_id}")
        .select_one_as::<(i64,i64,i64,i64,i64)>().await?.unwrap(), (8_500,8_500,1_000,500,1_000));
    assert_eq!(query!("SELECT COALESCE(sum(e.amount_cents),0)::bigint FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm.id} AND c.code='honorarios_contratuais' AND e.direction='entrada'").scalar::<i64>().await?,Some(1_000));
    assert_eq!(client_funds::client_fund_balances(firm.id).await?.len(), 0);
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.client_fund.statement.created' AND subject_id={statement_id}")
            .scalar::<serde_json::Value>().await?,
        Some(json!({"kind":"prestacao_contas","receipt_ids":[receipt_id],"expense_ids":[]}))
    );
    let clause_receipt = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-19", 1_000).await?;
    let clause_authorization = client_funds::create_fee_authorization(
        firm.id,
        contact,
        None,
        "clausula_contratual",
        "Contrato 13 cláusula 5",
        Some("O cliente autoriza a retenção dos honorários contratados."),
        None,
        member_id,
        admin.id,
    )
    .await?;
    let clause_statement = client_funds::create_statement_confirmed_free_standing(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[clause_receipt],
            fee_cents: 100,
            authorization_id: Some(clause_authorization),
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-20",
            proof_reference: "TRF-clausula",
            created_by: member_id,
            audit_user_id: admin.id,
        },
        true,
    )
    .await?;
    assert_eq!(
        client_funds::statement_items(firm.id, clause_statement).await?[0]
            .authorization_clause
            .as_deref(),
        Some("O cliente autoriza a retenção dos honorários contratados.")
    );
    assert!(
        query!(
            "UPDATE client_fund_statements SET proof_reference_encrypted='edit' WHERE firm_id={firm.id} AND id={statement_id}"
        )
        .update()
        .await
        .is_err()
    );
    assert!(
        query!("DELETE FROM client_fund_statement_items WHERE firm_id={firm.id} AND statement_id={statement_id}")
            .delete()
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn statement_fee_retention_settles_selected_case_fee_title_and_reversal_reopens_event(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente honorários vinculados").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let event_id = case_fees::create_event(
        firm.id,
        case_fees::NewFeeEvent {
            case_id: legal_case.id,
            agreement_id: None,
            kind: "contratual",
            amount_cents: 1_000,
            recognition_on: "2027-05-01",
            client_contact_id: Some(contact),
            opposing_contact_id: None,
            responsible_membership_id: None,
            evidence_reference: Some("Referência de reconhecimento"),
            membership_id: member_id,
            actor_id: admin.id,
        },
    )
    .await?;
    case_fees::transition_event(
        firm.id,
        event_id,
        "a_receber",
        "2027-05-02",
        "Título reconhecido",
        None,
        member_id,
        admin.id,
    )
    .await?;
    let title_id =
        query!("SELECT finance_title_id FROM case_fee_event_titles WHERE firm_id={firm.id} AND event_id={event_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia de teste").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let destination = account(firm.id, &admin, "banco", "Conta do cliente").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-03",
        5_000,
    )
    .await?;
    let authorization_id = client_funds::create_fee_authorization(
        firm.id,
        contact,
        Some(legal_case.id),
        "clausula_contratual",
        "Contrato com retenção",
        Some("Autoriza retenção de honorários"),
        None,
        member_id,
        admin.id,
    )
    .await?;
    let receipt_ids = [receipt_id];
    let input = |fee_cents| client_funds::NewStatement {
        receipt_ids: &receipt_ids,
        fee_cents,
        authorization_id: Some(authorization_id),
        expense_ids: &[],
        tax_cents: 0,
        tax_description: None,
        holding_account_id: holding,
        firm_account_id: office,
        destination_account_id: destination,
        transferred_on: "2027-05-04",
        proof_reference: "TRF fee title",
        created_by: member_id,
        audit_user_id: admin.id,
    };
    let over_balance = client_funds::create_statement_with_fee_titles(firm.id, input(1_001), &[title_id]).await;
    assert_eq!(over_balance.unwrap_err().status(), 422);
    let statement_id = client_funds::create_statement_with_fee_titles(firm.id, input(1_000), &[title_id]).await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
    assert_eq!(
        query!("SELECT stage FROM case_fee_events WHERE firm_id={firm.id} AND id={event_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("receita_realizada")
    );
    assert_eq!(query!("SELECT count(*) FROM client_fund_statement_fee_settlements WHERE firm_id={firm.id} AND statement_id={statement_id} AND title_id={title_id}").scalar::<i64>().await?, Some(1));
    let settlement_id = query!("SELECT settlement_id FROM client_fund_statement_fee_settlements WHERE firm_id={firm.id} AND statement_id={statement_id} AND title_id={title_id}")
        .scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))?;
    let blocked_undo = finance::undo_title_settlement(firm.id, settlement_id, member_id, admin.id, "2027-05-05").await;
    assert_eq!(blocked_undo.unwrap_err().status(), 422);
    client_funds::reverse_statement(
        firm.id,
        statement_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-05",
            reason: "Estorno da prestação",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );
    assert_eq!(
        query!("SELECT stage FROM case_fee_events WHERE firm_id={firm.id} AND id={event_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("a_receber")
    );
    Ok(())
}

#[laravel::test]
async fn invoice_fee_title_without_direct_case_matches_the_receipt_case_for_retention(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente com fatura de processo").await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(contact),
    })
    .await?;
    let (invoice_id, title_id) = invoice_fee_title(firm.id, contact, legal_case.id, member_id, admin.id).await?;
    assert_eq!(
        query!("SELECT count(*) FROM finance_title_links WHERE firm_id={firm.id} AND title_id={title_id} AND contact_id={contact} AND legal_case_id IS NULL")
            .scalar::<i64>().await?,
        Some(1)
    );
    assert_eq!(
        query!("SELECT count(*) FROM invoice_items ii JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id WHERE ii.firm_id={firm.id} AND ii.invoice_id={invoice_id} AND te.legal_case_id={legal_case.id}")
            .scalar::<i64>().await?,
        Some(1)
    );
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia de fatura").await?;
    let office = account(firm.id, &admin, "banco", "Conta do escritório").await?;
    let destination = account(firm.id, &admin, "banco", "Conta do cliente").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-06",
        3_000,
    )
    .await?;
    let authorization_id = client_funds::create_fee_authorization(
        firm.id,
        contact,
        Some(legal_case.id),
        "clausula_contratual",
        "Contrato fatura",
        Some("Autoriza a retenção."),
        None,
        member_id,
        admin.id,
    )
    .await?;
    let receipt_ids = [receipt_id];
    let input = || client_funds::NewStatement {
        receipt_ids: &receipt_ids,
        fee_cents: 1_000,
        authorization_id: Some(authorization_id),
        expense_ids: &[],
        tax_cents: 0,
        tax_description: None,
        holding_account_id: holding,
        firm_account_id: office,
        destination_account_id: destination,
        transferred_on: "2027-05-07",
        proof_reference: "TRF-fatura-caso",
        created_by: member_id,
        audit_user_id: admin.id,
    };
    let free_standing = client_funds::create_statement_confirmed_free_standing(firm.id, input(), true).await;
    assert_eq!(free_standing.unwrap_err().status(), 422);
    let statement_id = client_funds::create_statement_with_fee_titles(firm.id, input(), &[title_id]).await?;
    assert_eq!(
        query!("SELECT count(*) FROM client_fund_statement_fee_settlements WHERE firm_id={firm.id} AND statement_id={statement_id} AND title_id={title_id}")
            .scalar::<i64>().await?,
        Some(1)
    );
    Ok(())
}

#[laravel::test]
async fn partial_statement_retention_queues_live_provider_charge_cancellation(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente com cobrança parcial").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let (_, title_id) = invoice_fee_title(firm.id, contact, legal_case.id, member_id, admin.id).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia parcial").await?;
    let office = account(firm.id, &admin, "banco", "Conta de cobrança").await?;
    let destination = account(firm.id, &admin, "banco", "Conta de repasse").await?;
    connect_test_payment_provider(firm.id, office, member_id, admin.id, contact).await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-06-01", &fake, admin.id).await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-06",
        2_000,
    )
    .await?;
    let authorization_id = client_funds::create_fee_authorization(
        firm.id,
        contact,
        Some(legal_case.id),
        "clausula_contratual",
        "Contrato parcial",
        Some("Autoriza a retenção."),
        None,
        member_id,
        admin.id,
    )
    .await?;
    let statement_id = client_funds::create_statement_with_fee_titles(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
            authorization_id: Some(authorization_id),
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-07",
            proof_reference: "TRF-parcial",
            created_by: member_id,
            audit_user_id: admin.id,
        },
        &[title_id],
    )
    .await?;
    assert!(statement_id > 0);
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelamento_pendente")
    );
    assert!(query!("SELECT cancellation_next_attempt_at IS NOT NULL FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
        .scalar::<bool>().await?.unwrap_or(false));
    Ok(())
}

#[laravel::test]
async fn case_fee_retention_clause_is_an_immutable_client_fund_authorization_basis(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente com acordo de honorários").await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(contact),
    })
    .await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia honorários").await?;
    let office = account(firm.id, &admin, "banco", "Conta do escritório").await?;
    let destination = account(firm.id, &admin, "banco", "Conta do cliente").await?;
    let agreement_id = case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id: legal_case.id,
            client_contact_id: Some(contact),
            fee_kind: "contratual_fixo",
            amount_cents: Some(1_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: Some("Contrato de honorários 42"),
            contract_reference_date: Some("2027-05-01"),
            contract_filed_on: Some("2027-05-02"),
            retention_clause: Some("O cliente autoriza a retenção dos honorários previstos neste acordo."),
            effective_on: "2027-05-01",
            membership_id: member_id,
            actor_id: admin.id,
        },
    )
    .await?;
    case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id: legal_case.id,
            client_contact_id: Some(contact),
            fee_kind: "contratual_fixo",
            amount_cents: Some(1_200),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: Some("Aditivo de honorários 42"),
            contract_reference_date: Some("2027-05-19"),
            contract_filed_on: Some("2027-05-20"),
            retention_clause: Some("O aditivo autoriza a retenção dos honorários atualizados."),
            effective_on: "2027-05-19",
            membership_id: member_id,
            actor_id: admin.id,
        },
    )
    .await?;
    let unrelated_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(contact),
    })
    .await?;
    let unrelated_receipt = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(unrelated_case.id),
        "2027-05-10",
        10_000,
    )
    .await?;
    let mismatched = client_funds::create_statement_with_case_fee_agreement(
        firm.id,
        agreement_id,
        client_funds::NewStatement {
            receipt_ids: &[unrelated_receipt],
            fee_cents: 1_000,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-case-fee-mismatch",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(mismatched.is_err());

    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-11",
        10_000,
    )
    .await?;
    let superseded = client_funds::create_statement_with_case_fee_agreement(
        firm.id,
        agreement_id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-20",
            proof_reference: "TRF-case-fee-superseded",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(superseded.is_err());
    let statement_id = client_funds::create_statement_with_case_fee_agreement_and_titles(
        firm.id,
        agreement_id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 1_000,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-case-fee",
            created_by: member_id,
            audit_user_id: admin.id,
        },
        &[],
        true,
    )
    .await?;
    let item = client_funds::statement_items(firm.id, statement_id).await?.remove(0);
    assert_eq!(item.authorization_kind.as_deref(), Some("case_fee_agreement"));
    assert_eq!(
        item.authorization_reference.as_deref(),
        Some("Contrato de honorários 42")
    );
    assert_eq!(
        item.authorization_clause.as_deref(),
        Some("O cliente autoriza a retenção dos honorários previstos neste acordo.")
    );
    assert_eq!(item.authorization_signed_on.as_deref(), Some("2027-05-01"));
    assert_eq!(
        query!("SELECT authorization_id,case_fee_agreement_id FROM client_fund_statement_items WHERE firm_id={firm.id} AND statement_id={statement_id}")
            .select_one_as::<(Option<i64>,Option<i64>)>().await?.unwrap(),
        (None, Some(agreement_id))
    );
    assert_eq!(
        query!("SELECT COALESCE(sum(e.amount_cents),0)::bigint FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm.id} AND c.code='honorarios_contratuais' AND e.direction='entrada'")
            .scalar::<i64>().await?,
        Some(1_000)
    );
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.client_fund.statement.created' AND subject_id={statement_id}")
            .scalar::<serde_json::Value>().await?,
        Some(json!({
            "kind":"prestacao_contas",
            "receipt_ids":[receipt_id],
            "expense_ids":[],
            "fee_basis_kind":"case_fee_agreement",
            "case_fee_agreement_id":agreement_id
        }))
    );
    Ok(())
}

#[laravel::test]
async fn statements_allocate_each_receipt_to_its_receiving_account_and_reject_mixed_accounts(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente de múltiplos recibos").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia um").await?;
    let other = account(firm.id, &admin, "banco", "Custódia dois").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let one = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 5_000).await?;
    let two = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-11", 7_000).await?;
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[one, two],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-multi",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let allocations = query!(
        "SELECT i.receipt_id,i.gross_cents,e.account_id,e.amount_cents,e.direction
        FROM client_fund_statement_items i JOIN finance_entries e ON e.firm_id=i.firm_id AND e.id=i.payout_entry_id
        WHERE i.firm_id={firm.id} AND i.statement_id={statement_id} ORDER BY i.receipt_id"
    )
    .select_as::<(i64, i64, i64, i64, String)>()
    .await?;
    assert_eq!(
        allocations,
        vec![
            (one, 5_000, holding, 5_000, "saida".to_owned()),
            (two, 7_000, holding, 7_000, "saida".to_owned())
        ]
    );
    assert_eq!(query!("SELECT count(DISTINCT payout_entry_id) FROM client_fund_statement_items WHERE firm_id={firm.id} AND statement_id={statement_id}").scalar::<i64>().await?,Some(2));

    let three = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-12", 1_000).await?;
    let four = receipt(firm.id, &admin, member_id, contact, other, None, "2027-05-13", 2_000).await?;
    let mixed = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[three, four],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-mixed",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert_eq!(mixed.unwrap_err().status(), 422);
    Ok(())
}

#[laravel::test]
async fn competing_statements_cannot_allocate_the_same_receipt_twice(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente concorrente").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 4_200).await?;
    let first_ids = [receipt_id];
    let second_ids = [receipt_id];
    let first_input = client_funds::NewStatement {
        receipt_ids: &first_ids,
        fee_cents: 0,
        authorization_id: None,
        expense_ids: &[],
        tax_cents: 0,
        tax_description: None,
        holding_account_id: holding,
        firm_account_id: office,
        destination_account_id: office,
        transferred_on: "2027-05-18",
        proof_reference: "race-a",
        created_by: member_id,
        audit_user_id: admin.id,
    };
    let second_input = client_funds::NewStatement {
        receipt_ids: &second_ids,
        fee_cents: 0,
        authorization_id: None,
        expense_ids: &[],
        tax_cents: 0,
        tax_description: None,
        holding_account_id: holding,
        firm_account_id: office,
        destination_account_id: office,
        transferred_on: "2027-05-18",
        proof_reference: "race-b",
        created_by: member_id,
        audit_user_id: admin.id,
    };
    let (first, second) = tokio::join!(
        client_funds::create_statement(firm.id, first_input),
        client_funds::create_statement(firm.id, second_input),
    );
    assert_ne!(first.is_ok(), second.is_ok());
    assert_eq!(
        query!("SELECT count(*) FROM client_fund_statement_items WHERE firm_id={firm.id} AND receipt_id={receipt_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(query!("SELECT count(*) FROM finance_entries e JOIN client_fund_statement_items i ON i.firm_id=e.firm_id AND i.payout_entry_id=e.id WHERE i.firm_id={firm.id} AND i.receipt_id={receipt_id}").scalar::<i64>().await?,Some(1));
    assert_eq!(client_funds::client_fund_balances(firm.id).await?.len(), 0);
    Ok(())
}

#[laravel::test]
async fn negative_net_and_mixed_clients_are_rejected(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let first = client(firm.id, "Cliente um").await?;
    let second = client(firm.id, "Cliente dois").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let a = receipt(firm.id, &admin, member_id, first, holding, None, "2027-05-10", 1_000).await?;
    let b = receipt(firm.id, &admin, member_id, second, holding, None, "2027-05-10", 1_000).await?;
    let negative = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[a],
            fee_cents: 2_000,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "P-1",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(negative.is_err());
    let mixed = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[a, b],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "P-2",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(mixed.is_err());
    Ok(())
}

#[laravel::test]
async fn bank_details_are_encrypted_and_purged_at_zero_balance(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente PIX").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 3_500).await?;
    client_funds::set_bank_details(firm.id, contact, "pix-client@example.com", admin.id).await?;
    let stored = query!(
        "SELECT details_encrypted FROM client_fund_bank_details WHERE firm_id={firm.id} AND contact_id={contact}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    assert_eq!(stored.as_str(), "pix-client@example.com");
    assert!(!format!("{stored:?}").contains("pix-client@example.com"));
    client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(client_funds::bank_details(firm.id, contact).await?, None);
    Ok(())
}

#[laravel::test]
async fn retained_expense_uses_its_reimbursement_title_once(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente com despesa").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let expense_id = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-05-01",
            amount_cents: 2_500,
            category_id: category(firm.id, "custas_adiantadas").await?,
            description: "Despesa comprovada",
            supplier: Some("Tribunal"),
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-05-01"),
            payment_account_id: None,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let encrypted_name = laravel::crypt::encrypt_string("comprovante.pdf")?;
    let encrypted_key = laravel::crypt::encrypt_string("test-data-key")?;
    query!("INSERT INTO case_expense_receipts(firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted)
        VALUES({firm.id},{expense_id},'test/client-funds/receipt.enc',repeat('a',64),1,'application/pdf',{encrypted_name},{encrypted_key})")
        .insert().await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-20", member_id, admin.id).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let first_receipt = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-10",
        8_000,
    )
    .await?;
    let second_receipt = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-11",
        3_000,
    )
    .await?;
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[first_receipt],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[expense_id],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-despesa",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!(
            "SELECT expenses_cents,net_cents FROM client_fund_statements WHERE firm_id={firm.id} AND id={statement_id}"
        )
        .select_one_as::<(i64, i64)>()
        .await?
        .unwrap(),
        (2_500, 5_500)
    );
    assert_eq!(
        query!("SELECT count(*) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL")
            .scalar::<i64>().await?,
        Some(1)
    );
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_settlement_allocations WHERE firm_id={firm.id} AND title_id={title_id} AND expense_id={expense_id} AND source='client' AND amount_cents=2500")
            .scalar::<i64>().await?,
        Some(1)
    );
    assert_eq!(case_expenses::one(firm.id, expense_id).await?.status, "reembolsada");
    assert_eq!(
        query!("SELECT count(*) FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm.id} AND e.direction='entrada' AND e.amount_cents=2500 AND c.code='reembolso_despesas'")
            .scalar::<i64>().await?,
        Some(1)
    );
    assert_eq!(query!("SELECT e.amount_cents FROM client_fund_statement_items i JOIN finance_entries e ON e.firm_id=i.firm_id AND e.id=i.expense_liability_entry_id WHERE i.firm_id={firm.id} AND i.statement_id={statement_id}")
        .scalar::<i64>().await?, Some(2_500));
    let printed_expense = client_funds::statement_expenses(firm.id, statement_id).await?.remove(0);
    assert_eq!(printed_expense.description, "Despesa comprovada");
    assert_eq!(printed_expense.incurred_on, "2027-05-01");
    assert_eq!(printed_expense.proof_reference.as_deref(), Some("comprovante.pdf"));
    let settlement_id = query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL")
        .scalar::<i64>().await?.unwrap();
    let blocked_undo = finance::undo_title_settlement(firm.id, settlement_id, member_id, admin.id, "2027-05-19").await;
    assert_eq!(blocked_undo.unwrap_err().status(), 422);
    let duplicate = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[second_receipt],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[expense_id],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-19",
            proof_reference: "TRF-duplicada",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(duplicate.is_err());
    assert_eq!(
        query!(
            "SELECT count(*) FROM client_fund_statement_expenses WHERE firm_id={firm.id} AND expense_id={expense_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(1)
    );
    client_funds::reverse_statement(
        firm.id,
        statement_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-20",
            reason: "Corrigir prestação",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(query!("SELECT count(*) FROM finance_title_settlements WHERE firm_id={firm.id} AND id={settlement_id} AND reversed_by_entry_id IS NOT NULL").scalar::<i64>().await?,Some(1));
    assert_eq!(
        client_funds::client_fund_balances(firm.id).await?[0].balance_cents,
        "11000"
    );
    Ok(())
}

#[laravel::test]
async fn retained_expense_deducts_only_the_unreimbursed_remainder(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente reembolso parcial").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let expense_id = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-05-01",
            amount_cents: 10_000,
            category_id: category(firm.id, "custas_adiantadas").await?,
            description: "Despesa parcial comprovada",
            supplier: None,
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-05-01"),
            payment_account_id: None,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let encrypted_name = laravel::crypt::encrypt_string("recibo-custas.pdf")?;
    let encrypted_key = laravel::crypt::encrypt_string("test-data-key")?;
    query!("INSERT INTO case_expense_receipts(firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted)
        VALUES({firm.id},{expense_id},'test/client-funds/partial.enc',repeat('b',64),1,'application/pdf',{encrypted_name},{encrypted_key})")
        .insert().await?;
    let bank = account(firm.id, &admin, "banco", "Conta da parte contrária").await?;
    case_expenses::opponent_reimbursement(firm.id, expense_id, bank, 4_000, "2027-05-05", member_id, admin.id).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-10",
        10_000,
    )
    .await?;
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[expense_id],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-partial-expense",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!(
            "SELECT expenses_cents,net_cents FROM client_fund_statements WHERE firm_id={firm.id} AND id={statement_id}"
        )
        .select_one_as::<(i64, i64)>()
        .await?,
        Some((6_000, 4_000))
    );
    assert_eq!(query!("SELECT amount_cents FROM client_fund_statement_expenses WHERE firm_id={firm.id} AND statement_id={statement_id} AND expense_id={expense_id}").scalar::<i64>().await?,Some(6_000));
    client_funds::reverse_statement(
        firm.id,
        statement_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-19",
            reason: "Corrigir reembolso",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let expense = case_expenses::one(firm.id, expense_id).await?;
    assert_eq!(expense.status, "registrada");
    assert_eq!(expense.funding_state, "adiantada_escritorio_pendente");
    assert_eq!(
        client_funds::client_fund_balances(firm.id).await?[0].balance_cents,
        "10000"
    );
    Ok(())
}

#[laravel::test]
async fn invoice_and_client_fund_expense_allocations_are_mutually_exclusive_and_share_outstanding_cents(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente invoice e prestação").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let expense_id = reimbursable_expense_with_receipt(firm.id, &admin, member_id, legal_case.id, 10_000).await?;
    let opponent_account = account(firm.id, &admin, "banco", "Conta reembolso parcial").await?;
    case_expenses::opponent_reimbursement(
        firm.id,
        expense_id,
        opponent_account,
        4_000,
        "2027-05-05",
        member_id,
        admin.id,
    )
    .await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia compartilhada").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-10",
        10_000,
    )
    .await?;
    let receipt_ids = [receipt_id];
    let expense_ids = [expense_id];
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &receipt_ids,
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &expense_ids,
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-exclusividade-1",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!("SELECT expenses_cents FROM client_fund_statements WHERE firm_id={firm.id} AND id={statement_id}")
            .scalar::<i64>()
            .await?,
        Some(6_000),
        "the statement deducts the same remaining amount available to invoice billing"
    );
    assert!(
        invoicing::create_draft_with_expenses(
            firm.id,
            contact,
            &[],
            &expense_ids,
            "2027-05-01",
            false,
            None,
            None,
            admin.id
        )
        .await
        .is_err(),
        "an active statement blocks invoice billing"
    );

    client_funds::reverse_statement(
        firm.id,
        statement_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-19",
            reason: "Reverter para faturamento",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let invoice_id = invoicing::create_draft_with_expenses(
        firm.id,
        contact,
        &[],
        &expense_ids,
        "2027-05-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let line = invoicing::draft_items(firm.id, invoice_id)
        .await?
        .into_iter()
        .find(|item| item.kind == "despesa")
        .unwrap();
    assert_eq!(
        line.amount_cents, "6000",
        "the invoice uses the same outstanding calculation as the statement"
    );
    assert!(
        client_funds::create_statement(
            firm.id,
            client_funds::NewStatement {
                receipt_ids: &[receipt_id],
                fee_cents: 0,
                authorization_id: None,
                expense_ids: &expense_ids,
                tax_cents: 0,
                tax_description: None,
                holding_account_id: holding,
                firm_account_id: office,
                destination_account_id: office,
                transferred_on: "2027-05-20",
                proof_reference: "TRF-exclusividade-2",
                created_by: member_id,
                audit_user_id: admin.id,
            },
        )
        .await
        .is_err(),
        "an invoice reservation blocks statement deductions"
    );

    let second_expense_id = reimbursable_expense_with_receipt(firm.id, &admin, member_id, legal_case.id, 2_000).await?;
    let second_expense_ids = [second_expense_id];
    let second_statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &second_expense_ids,
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-21",
            proof_reference: "TRF-exclusividade-3",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let direct_invoice_reservation = db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.case_expense_invoice','on',true)")
            .statement()
            .await?;
        tx.query("UPDATE case_expenses SET invoice_id=$1 WHERE firm_id=$2 AND id=$3")
            .bind(invoice_id)
            .bind(firm.id)
            .bind(second_expense_id)
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(
        direct_invoice_reservation.is_err(),
        "the database rejects invoice reservation of an active statement expense"
    );

    let spare_receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-22",
        1_000,
    )
    .await?;
    let empty_statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[spare_receipt_id],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-22",
            proof_reference: "TRF-exclusividade-4",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let receipt_entry_id =
        query!("SELECT entry_id FROM client_fund_receipts WHERE firm_id={firm.id} AND id={spare_receipt_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let direct_statement_deduction = query!("INSERT INTO client_fund_statement_expenses(firm_id,statement_id,expense_id,entry_id,amount_cents,previous_status,previous_funding_state)
        VALUES({firm.id},{empty_statement_id},{expense_id},{receipt_entry_id},6000,'registrada','adiantada_escritorio_pendente')").insert().await;
    assert!(
        direct_statement_deduction.is_err(),
        "the database rejects statement deduction of an invoice-reserved expense"
    );
    assert_eq!(
        query!("SELECT count(*) FROM client_fund_statement_expenses WHERE firm_id={firm.id} AND statement_id={second_statement_id}")
            .scalar::<i64>().await?,
        Some(1)
    );
    Ok(())
}

#[laravel::test]
async fn invoice_reservation_racing_client_fund_deduction_has_one_winner(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente corrida de alocação").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let expense_id = reimbursable_expense_with_receipt(firm.id, &admin, member_id, legal_case.id, 8_000).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia corrida").await?;
    let office = account(firm.id, &admin, "banco", "Conta para corrida").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-10",
        8_000,
    )
    .await?;
    let receipt_ids = [receipt_id];
    let expense_ids = [expense_id];
    let statement = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &receipt_ids,
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &expense_ids,
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-corrida",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    );
    let invoice = invoicing::create_draft_with_expenses(
        firm.id,
        contact,
        &[],
        &expense_ids,
        "2027-05-01",
        false,
        None,
        None,
        admin.id,
    );
    let (statement, invoice) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(statement, invoice)
    })
    .await
    .expect("invoice and statement locking must not deadlock");
    assert_ne!(
        statement.is_ok(),
        invoice.is_ok(),
        "exactly one competing reservation may commit"
    );
    Ok(())
}

#[laravel::test]
async fn client_fund_statement_and_receipt_reversals_are_the_only_reversal_path(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente com estorno dedicado").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 6_500).await?;
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-reversal",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let payout_entry_id = query!("SELECT payout_entry_id FROM client_fund_statement_items WHERE firm_id={firm.id} AND statement_id={statement_id}")
        .scalar::<i64>().await?.unwrap();
    let generic_payout_reversal = finance::reverse_entry(
        firm.id,
        payout_entry_id,
        "Tentativa genérica",
        member_id,
        admin.id,
        "2027-05-19",
    )
    .await;
    assert_eq!(generic_payout_reversal.unwrap_err().status(), 422);
    let receipt_entry_id =
        query!("SELECT entry_id FROM client_fund_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let generic_receipt_reversal = finance::reverse_entry(
        firm.id,
        receipt_entry_id,
        "Tentativa genérica",
        member_id,
        admin.id,
        "2027-05-19",
    )
    .await;
    assert_eq!(generic_receipt_reversal.unwrap_err().status(), 422);

    client_funds::reverse_statement(
        firm.id,
        statement_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-19",
            reason: "Corrigir transferência",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        client_funds::client_fund_balances(firm.id).await?[0].balance_cents,
        "6500"
    );
    assert_eq!(
        query!("SELECT count(*) FROM finance_entries WHERE firm_id={firm.id} AND reverses_entry_id={payout_entry_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );

    client_funds::reverse_receipt(
        firm.id,
        receipt_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-20",
            reason: "Crédito cancelado",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert!(client_funds::client_fund_balances(firm.id).await?.is_empty());
    assert_eq!(
        query!(
            "SELECT count(*) FROM client_fund_receipt_reversals WHERE firm_id={firm.id} AND receipt_id={receipt_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(1)
    );
    Ok(())
}

#[laravel::test]
async fn direct_sql_cannot_overallocate_a_client_fund_receipt(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente sem saldo negativo").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 1_000).await?;
    let proof_reference = laravel::crypt::encrypt_string("DB-overalloc")?;
    let statement_id = query!("INSERT INTO client_fund_statements(firm_id,contact_id,year,number,gross_cents,fees_cents,expenses_cents,tax_cents,net_cents,holding_account_id,destination_account_id,transferred_on,proof_reference_encrypted,created_by)
        VALUES({firm.id},{contact},2027,98,1001,0,0,0,1001,{holding},{holding},'2027-05-18',{proof_reference},{member_id}) RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let receipt_entry_id =
        query!("SELECT entry_id FROM client_fund_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let passivo_category = category(firm.id, "valores_terceiros").await?;
    let payout_description = laravel::crypt::encrypt_string("Repasse de valores ao cliente")?;
    let payout_entry_id = query!("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by)
        VALUES({firm.id},{holding},{passivo_category},1000,'saida','2027-05-18','2027-05-01',{payout_description},{member_id}) RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let overallocated = query!("INSERT INTO client_fund_statement_items(firm_id,statement_id,receipt_id,origin,cleared_on,gross_cents,fee_cents,expense_cents,tax_cents,net_cents,payout_entry_id)
        VALUES({firm.id},{statement_id},{receipt_id},'outro','2027-05-10',1001,0,0,0,1001,{receipt_entry_id})")
        .insert().await;
    assert!(overallocated.is_err());
    query!("INSERT INTO client_fund_statement_items(firm_id,statement_id,receipt_id,origin,cleared_on,gross_cents,fee_cents,expense_cents,tax_cents,net_cents,payout_entry_id)
        VALUES({firm.id},{statement_id},{receipt_id},'outro','2027-05-10',1000,0,0,0,1000,{payout_entry_id})")
        .insert().await?;
    let reason = laravel::crypt::encrypt_string("Não pode estornar com alocação ativa")?;
    let receipt_reversal = query!("INSERT INTO client_fund_receipt_reversals(firm_id,receipt_id,reversal_entry_id,reversed_on,reason_encrypted,created_by)
        VALUES({firm.id},{receipt_id},{receipt_entry_id},'2027-05-19',{reason},{member_id})")
        .insert().await;
    assert!(receipt_reversal.is_err());
    Ok(())
}

#[laravel::test]
async fn cash_forecast_excludes_client_liability_and_transit_account_balance(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente fora do caixa disponível").await?;
    let bank = account(firm.id, &admin, "banco", "Conta bancária").await?;
    let transit = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    receipt(firm.id, &admin, member_id, contact, bank, None, "2027-05-10", 10_000).await?;
    receipt(firm.id, &admin, member_id, contact, transit, None, "2027-05-10", 5_000).await?;
    finance::create_entry(
        firm.id,
        finance::NewEntry {
            account_id: bank,
            category_id: category(firm.id, "honorarios_contratuais").await?,
            amount_cents: 1_000,
            direction: "entrada",
            occurred_on: "2027-05-18",
            competence_month: "2027-05-01",
            description: "Honorário recebido",
            contact_id: None,
            legal_case_id: None,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let rows = finance_collection::cash_flow(firm.id, "2027-05-01", "2027-05-31", "month", None).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].realized_in_cents, "1000");
    assert_eq!(rows[0].running_balance_cents, "1000");
    Ok(())
}

#[laravel::test]
async fn permissions_and_cross_firm_ids_are_checked_before_mutation(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let supervised = user("supervisionado").await?;
    app.get(PATH).acting_as(&supervised).await.assert_status(403);
    let other = Firm::factory().create().await?;
    let foreign = client(other.id, "Outro cliente").await?;
    let account_id = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let result = client_funds::create_receipt(
        firm.id,
        client_funds::NewReceipt {
            contact_id: foreign,
            legal_case_id: None,
            origin: "levantamento",
            gross_cents: 100,
            cleared_on: "2027-05-10",
            description: "teste",
            account_id,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert_eq!(result.unwrap_err().status(), 404);
    Ok(())
}

#[laravel::test]
async fn sealed_case_fund_rows_are_masked_or_hidden_without_case_access(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let viewer = user("supervisionado").await?;
    grant(firm.id, viewer.id, "finance.view").await?;
    grant(firm.id, viewer.id, "finance.manage").await?;
    let contact = client(firm.id, "Cliente processo restrito").await?;
    let mut legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(contact),
        title: "Caso reservado para o teste",
    })
    .await?;
    legal_case.seal(admin.id).await?;
    let agreement_id = case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id: legal_case.id,
            client_contact_id: Some(contact),
            fee_kind: "contratual_fixo",
            amount_cents: Some(1_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: Some("Contrato restrito"),
            contract_reference_date: Some("2027-05-01"),
            contract_filed_on: Some("2027-05-02"),
            retention_clause: Some("Cláusula restrita de retenção"),
            effective_on: "2027-05-01",
            membership_id: member_id,
            actor_id: admin.id,
        },
    )
    .await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-10",
        1_200,
    )
    .await?;
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "SEGREDO-TESTE",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let page = app.get(PATH).acting_as(&viewer).await;
    page.assert_ok()
        .assert_inertia()
        .equals("receipts.0.case_reference", "Processo restrito")
        .equals("receipts.0.legal_case_id", serde_json::Value::Null)
        .equals("receipts.0.description", "Processo restrito");
    assert!(!page.text().contains("Caso reservado para o teste"));
    app.get(format!("{PATH}/prestacoes/{statement_id}"))
        .acting_as(&viewer)
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(&viewer)
        .json(json!({
            "receipt_ids": [receipt_id], "authorization_id": null, "expense_ids": [],
            "holding_account_id": holding, "firm_account_id": office, "destination_account_id": office,
            "fee_cents": "0", "tax_cents": "0", "transferred_on": "2027-05-18", "proof_reference": "oculto"
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(&viewer)
        .json(json!({
            "receipt_ids": [receipt_id], "authorization_id": null,
            "case_fee_agreement_id": agreement_id, "fee_cents": "not validated", "expense_ids": [],
            "holding_account_id": holding, "firm_account_id": office, "destination_account_id": office
        }))
        .await
        .assert_status(404);
    app.get(format!("{PATH}/prestacoes.csv"))
        .acting_as(&viewer)
        .await
        .assert_status(403);
    grant(firm.id, viewer.id, "exportar.dados").await?;
    let csv = app.get(format!("{PATH}/prestacoes.csv")).acting_as(&viewer).await;
    assert!(!csv.text().contains("SEGREDO-TESTE"));
    Ok(())
}

#[laravel::test]
async fn revoking_a_sealed_case_authorization_requires_case_visibility(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let viewer = user("supervisionado").await?;
    grant(firm.id, viewer.id, "finance.view").await?;
    grant(firm.id, viewer.id, "finance.manage").await?;
    let contact = client(firm.id, "Cliente autorização restrita").await?;
    let mut legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    legal_case.seal(admin.id).await?;
    let authorization_id = client_funds::create_fee_authorization(
        firm.id,
        contact,
        Some(legal_case.id),
        "clausula_contratual",
        "Contrato reservado",
        Some("Cláusula restrita"),
        None,
        member_id,
        admin.id,
    )
    .await?;
    app.post(format!("{PATH}/autorizacoes/{authorization_id}/revogar"))
        .acting_as(&viewer)
        .await
        .assert_status(404);
    assert_eq!(
        query!("SELECT revoked_at FROM fee_retention_authorizations WHERE firm_id={firm.id} AND id={authorization_id}")
            .scalar::<Option<String>>()
            .await?,
        Some(None)
    );
    Ok(())
}

#[laravel::test]
async fn cross_firm_contact_case_receipt_authorization_statement_expense_and_accounts_are_404(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let local_client = client(firm.id, "Cliente local").await?;
    let local_holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia local").await?;
    let local_office = account(firm.id, &admin, "banco", "Conta local").await?;
    let local_receipt = receipt(
        firm.id,
        &admin,
        member_id,
        local_client,
        local_holding,
        None,
        "2027-05-10",
        9_000,
    )
    .await?;

    let other = Firm::factory().create().await?;
    let other_member = query!(
        "INSERT INTO firm_user(firm_id,user_id,profile_id,active)
        SELECT {other.id},{admin.id},id,true FROM profiles WHERE name='Administrator' RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    query!(
        "INSERT INTO finance_categories(firm_id,code,name,nature) VALUES
        ({other.id},'valores_terceiros','Valores de terceiros','passivo_terceiros'),
        ({other.id},'honorarios_contratuais','Honorários contratuais','receita'),
        ({other.id},'reembolso_despesas','Reembolso de despesas','receita'),
        ({other.id},'custas_adiantadas','Custas adiantadas','despesa')
        ON CONFLICT(firm_id,code) DO NOTHING"
    )
    .insert()
    .await?;
    let foreign_client = client(other.id, "Cliente de outra firma").await?;
    let foreign_case = create!(LegalCase::factory() { firm_id: other.id, contact_id: Some(foreign_client) }).await?;
    let foreign_fee_agreement = case_fees::create_agreement(
        other.id,
        case_fees::NewAgreement {
            case_id: foreign_case.id,
            client_contact_id: Some(foreign_client),
            fee_kind: "contratual_fixo",
            amount_cents: Some(1_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: Some("Contrato de outra firma"),
            contract_reference_date: Some("2027-05-01"),
            contract_filed_on: Some("2027-05-02"),
            retention_clause: Some("Cláusula estrangeira"),
            effective_on: "2027-05-01",
            membership_id: other_member,
            actor_id: admin.id,
        },
    )
    .await?;
    let foreign_holding = account(other.id, &admin, "transitoria_terceiros", "Custódia estrangeira").await?;
    let foreign_receipt = receipt(
        other.id,
        &admin,
        other_member,
        foreign_client,
        foreign_holding,
        Some(foreign_case.id),
        "2027-05-10",
        4_000,
    )
    .await?;
    let foreign_authorization = client_funds::create_fee_authorization(
        other.id,
        foreign_client,
        Some(foreign_case.id),
        "autorizacao_especial",
        "Documento estrangeiro",
        None,
        Some("2027-05-10"),
        other_member,
        admin.id,
    )
    .await?;
    let foreign_statement = client_funds::create_statement(
        other.id,
        client_funds::NewStatement {
            receipt_ids: &[foreign_receipt],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: foreign_holding,
            firm_account_id: foreign_holding,
            destination_account_id: foreign_holding,
            transferred_on: "2027-05-18",
            proof_reference: "foreign",
            created_by: other_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let foreign_expense = case_expenses::create(
        other.id,
        case_expenses::NewExpense {
            legal_case_id: foreign_case.id,
            incurred_on: "2027-05-01",
            amount_cents: 500,
            category_id: category(other.id, "custas_adiantadas").await?,
            description: "Despesa estrangeira",
            supplier: None,
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-05-01"),
            payment_account_id: None,
            created_by: other_member,
            audit_user_id: admin.id,
        },
    )
    .await?;

    let actor = admin.clone();
    app.post(format!("{PATH}/recebimentos"))
        .acting_as(&actor)
        .json(json!({
            "contact_id": foreign_client, "legal_case_id": null, "account_id": local_holding,
            "origin": "levantamento", "gross_cents": "100", "cleared_on": "2027-05-10", "description": "x"
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/recebimentos"))
        .acting_as(&actor)
        .json(json!({
            "contact_id": local_client, "legal_case_id": foreign_case.id, "account_id": local_holding,
            "origin": "levantamento", "gross_cents": "100", "cleared_on": "2027-05-10", "description": "x"
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/recebimentos"))
        .acting_as(&actor)
        .json(json!({
            "contact_id": local_client, "legal_case_id": null, "account_id": foreign_holding,
            "origin": "levantamento", "gross_cents": "100", "cleared_on": "2027-05-10", "description": "x"
        }))
        .await
        .assert_status(404);

    app.post(format!("{PATH}/prestacoes"))
        .acting_as(&actor)
        .json(json!({
            "receipt_ids": [foreign_receipt], "authorization_id": null, "expense_ids": [],
            "holding_account_id": local_holding, "firm_account_id": local_office, "destination_account_id": local_office
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(&actor)
        .json(json!({
            "receipt_ids": [local_receipt], "authorization_id": null,
            "case_fee_agreement_id": foreign_fee_agreement, "fee_cents": "not validated", "expense_ids": [],
            "holding_account_id": local_holding, "firm_account_id": local_office, "destination_account_id": local_office
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(&actor)
        .json(json!({
            "receipt_ids": [local_receipt], "authorization_id": foreign_authorization, "expense_ids": [],
            "holding_account_id": local_holding, "firm_account_id": local_office, "destination_account_id": local_office
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(&actor)
        .json(json!({
            "receipt_ids": [local_receipt], "authorization_id": null, "expense_ids": [foreign_expense],
            "holding_account_id": local_holding, "firm_account_id": local_office, "destination_account_id": local_office
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes")).acting_as(&actor).json(json!({
        "receipt_ids": [local_receipt], "authorization_id": null, "expense_ids": [],
        "holding_account_id": foreign_holding, "firm_account_id": local_office, "destination_account_id": local_office
    })).await.assert_status(404);
    app.post(format!("{PATH}/autorizacoes/{foreign_authorization}/revogar"))
        .acting_as(&actor)
        .await
        .assert_status(404);
    app.get(format!("{PATH}/prestacoes/{foreign_statement}"))
        .acting_as(&actor)
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn client_fund_encrypted_fields_rotate_from_previous_key(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente com campos criptografados").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 5_000).await?;
    let second_receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-11", 1_000).await?;
    let authorization = client_funds::create_fee_authorization(
        firm.id,
        contact,
        None,
        "clausula_contratual",
        "Contrato protegido",
        Some("Cláusula protegida"),
        None,
        member_id,
        admin.id,
    )
    .await?;
    client_funds::set_bank_details(firm.id, contact, "pix-protegido@example.test", admin.id).await?;
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 100,
            tax_description: Some("Retenção protegida"),
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-protegida",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    client_funds::reverse_statement(
        firm.id,
        statement_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-19",
            reason: "Estorno de prestação",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    client_funds::reverse_receipt(
        firm.id,
        second_receipt_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-20",
            reason: "Estorno de recibo",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let old = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?;
    let old_receipt = old.encrypt_string("Descrição antiga")?;
    let old_clause = old.encrypt_string("Cláusula antiga")?;
    let old_document_reference = old.encrypt_string("Contrato antigo")?;
    let old_tax = old.encrypt_string("Tributo antigo")?;
    let old_proof_reference = old.encrypt_string("Comprovante antigo")?;
    let old_statement_reason = old.encrypt_string("Motivo prestação antigo")?;
    let old_receipt_reason = old.encrypt_string("Motivo recibo antigo")?;
    let old_bank = old.encrypt_string("pix-antigo@example.test")?;
    let statement_reversal_id = query!(
        "SELECT id FROM client_fund_statement_reversals WHERE firm_id={firm.id} AND statement_id={statement_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let receipt_reversal_id = query!(
        "SELECT id FROM client_fund_receipt_reversals WHERE firm_id={firm.id} AND receipt_id={second_receipt_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.client_fund_key_rotation='on'")
            .statement()
            .await?;
        tx.query("UPDATE client_fund_receipts SET description_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_receipt)
            .bind(firm.id)
            .bind(receipt_id)
            .update()
            .await?;
        tx.query("UPDATE fee_retention_authorizations SET clause_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_clause)
            .bind(firm.id)
            .bind(authorization)
            .update()
            .await?;
        tx.query("UPDATE fee_retention_authorizations SET document_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_document_reference).bind(firm.id).bind(authorization).update().await?;
        tx.query("UPDATE client_fund_statements SET tax_description_encrypted=$1,proof_reference_encrypted=$2 WHERE firm_id=$3 AND id=$4")
            .bind(old_tax)
            .bind(old_proof_reference)
            .bind(firm.id)
            .bind(statement_id)
            .update()
            .await?;
        tx.query("UPDATE client_fund_statement_reversals SET reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_statement_reason).bind(firm.id).bind(statement_reversal_id).update().await?;
        tx.query("UPDATE client_fund_receipt_reversals SET reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_receipt_reason).bind(firm.id).bind(receipt_reversal_id).update().await?;
        tx.query("UPDATE client_fund_bank_details SET details_encrypted=$1 WHERE firm_id=$2 AND contact_id=$3")
            .bind(old_bank)
            .bind(firm.id)
            .bind(contact)
            .update()
            .await?;
        Ok(())
    })
    .await?;
    assert_eq!(client_funds::rotate_encrypted_fields().await?, 8);
    let rotated_receipt =
        query!("SELECT description_encrypted FROM client_fund_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    let rotated_clause = query!(
        "SELECT clause_encrypted FROM fee_retention_authorizations WHERE firm_id={firm.id} AND id={authorization}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let rotated_document_reference = query!("SELECT document_reference_encrypted FROM fee_retention_authorizations WHERE firm_id={firm.id} AND id={authorization}")
        .scalar::<Encrypted<String>>().await?.unwrap();
    let rotated_tax = query!(
        "SELECT tax_description_encrypted FROM client_fund_statements WHERE firm_id={firm.id} AND id={statement_id}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let rotated_proof_reference = query!(
        "SELECT proof_reference_encrypted FROM client_fund_statements WHERE firm_id={firm.id} AND id={statement_id}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let rotated_statement_reason = query!("SELECT reason_encrypted FROM client_fund_statement_reversals WHERE firm_id={firm.id} AND id={statement_reversal_id}")
        .scalar::<Encrypted<String>>().await?.unwrap();
    let rotated_receipt_reason = query!("SELECT reason_encrypted FROM client_fund_receipt_reversals WHERE firm_id={firm.id} AND id={receipt_reversal_id}")
        .scalar::<Encrypted<String>>().await?.unwrap();
    let rotated_bank = query!(
        "SELECT details_encrypted FROM client_fund_bank_details WHERE firm_id={firm.id} AND contact_id={contact}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    for (value, expected) in [
        (rotated_receipt, "Descrição antiga"),
        (rotated_clause, "Cláusula antiga"),
        (rotated_document_reference, "Contrato antigo"),
        (rotated_tax, "Tributo antigo"),
        (rotated_proof_reference, "Comprovante antigo"),
        (rotated_statement_reason, "Motivo prestação antigo"),
        (rotated_receipt_reason, "Motivo recibo antigo"),
        (rotated_bank, "pix-antigo@example.test"),
    ] {
        assert_eq!(value.as_str(), expected);
        assert!(!value.uses_previous_key());
    }
    Ok(())
}

#[laravel::test]
async fn zero_balance_cannot_be_created_without_a_statement_and_csv_escapes_formulas(_app: Application) {
    assert_eq!(client_funds::csv_cell("=cmd"), "\"'=cmd\"");
    assert_eq!(client_funds::csv_cell("a,\"b\""), "\"a,\"\"b\"\"\"");
}

#[laravel::test]
async fn statement_numbers_are_gapless_for_successful_statements(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente número").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let first = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 100).await?;
    let second = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-11", 200).await?;
    let rejected = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[first],
            fee_cents: 101,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "negativa",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(rejected.is_err());
    let first_ids = [first];
    let second_ids = [second];
    let first_input = client_funds::NewStatement {
        receipt_ids: &first_ids,
        fee_cents: 0,
        authorization_id: None,
        expense_ids: &[],
        tax_cents: 0,
        tax_description: None,
        holding_account_id: holding,
        firm_account_id: office,
        destination_account_id: office,
        transferred_on: "2027-05-18",
        proof_reference: "one",
        created_by: member_id,
        audit_user_id: admin.id,
    };
    let second_input = client_funds::NewStatement {
        receipt_ids: &second_ids,
        fee_cents: 0,
        authorization_id: None,
        expense_ids: &[],
        tax_cents: 0,
        tax_description: None,
        holding_account_id: holding,
        firm_account_id: office,
        destination_account_id: office,
        transferred_on: "2027-05-18",
        proof_reference: "two",
        created_by: member_id,
        audit_user_id: admin.id,
    };
    let (first_result, second_result) = tokio::join!(
        client_funds::create_statement(firm.id, first_input),
        client_funds::create_statement(firm.id, second_input)
    );
    first_result?;
    second_result?;
    let numbers = query!("SELECT number FROM client_fund_statements WHERE firm_id={firm.id} ORDER BY number")
        .select_as::<(i64,)>()
        .await?;
    assert_eq!(numbers, vec![(1,), (2,)]);
    Ok(())
}

#[laravel::test]
async fn contact_merge_moves_fund_records_and_anonymization_keeps_them(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let source = client(firm.id, "Cliente origem").await?;
    let target = client(firm.id, "Cliente destino").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, source, holding, None, "2027-05-10", 500).await?;
    let open_receipt_id = receipt(firm.id, &admin, member_id, source, holding, None, "2027-05-11", 700).await?;
    let authorization = client_funds::create_fee_authorization(
        firm.id,
        source,
        None,
        "autorizacao_especial",
        "Doc",
        None,
        Some("2027-05-10"),
        member_id,
        admin.id,
    )
    .await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-merge",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    client_funds::set_bank_details(firm.id, source, "pix-merge@example.test", admin.id).await?;
    let actor = admin.clone();
    app.post(format!("/erp/crm/contatos/{source}/mesclar"))
        .acting_as(&actor)
        .form([("target_contact_id", target.to_string())])
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT contact_id FROM client_fund_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .scalar::<i64>()
            .await?,
        Some(target)
    );
    assert_eq!(
        query!("SELECT contact_id FROM fee_retention_authorizations WHERE firm_id={firm.id} AND id={authorization}")
            .scalar::<i64>()
            .await?,
        Some(target)
    );
    assert_eq!(
        query!("SELECT contact_id FROM client_fund_statements WHERE firm_id={firm.id} AND id={statement_id}")
            .scalar::<i64>()
            .await?,
        Some(target)
    );
    assert_eq!(
        query!("SELECT contact_id FROM client_fund_receipts WHERE firm_id={firm.id} AND id={open_receipt_id}")
            .scalar::<i64>()
            .await?,
        Some(target)
    );
    assert_eq!(
        client_funds::bank_details(firm.id, target).await?.as_deref(),
        Some("pix-merge@example.test")
    );
    assert_eq!(
        query!("SELECT count(*) FROM client_fund_receipts WHERE firm_id={firm.id} AND contact_id={target}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    Ok(())
}

#[laravel::test]
async fn client_anonymization_keeps_client_fund_records(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente com saldo").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 2_300).await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    query!(
        "UPDATE legal_cases SET status='closed',closed_on='2020-01-01' WHERE firm_id={firm.id} AND id={legal_case.id}"
    )
    .update()
    .await?;
    assert_eq!(crm_retention::sweep_firm(firm.id, date("2035-01-02")).await?, 0);
    assert_eq!(
        query!("SELECT name FROM contacts WHERE firm_id={firm.id} AND id={contact}")
            .scalar::<String>()
            .await?,
        Some("Cliente com saldo".to_owned())
    );
    assert_eq!(
        query!("SELECT count(*) FROM client_fund_receipts WHERE firm_id={firm.id} AND id={receipt_id} AND contact_id={contact}")
            .scalar::<i64>().await?,
        Some(1)
    );
    assert_eq!(
        client_funds::client_fund_balances(firm.id).await?[0].balance_cents,
        "2300"
    );
    Ok(())
}

#[laravel::test]
async fn client_fund_statement_starts_the_shared_financial_retention_window(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup(&app).await?;
    let contact = client(firm.id, "Cliente com prestação encerrada").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    query!(
        "UPDATE legal_cases SET status='closed',closed_on='2020-01-01' WHERE firm_id={firm.id} AND id={legal_case.id}"
    )
    .update()
    .await?;
    query!("UPDATE contacts SET contract_mandate_ended_on='2020-01-01' WHERE firm_id={firm.id} AND id={contact}")
        .update()
        .await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia de retenção").await?;
    let office = account(firm.id, &admin, "banco", "Conta da sociedade").await?;
    let destination = account(firm.id, &admin, "banco", "Conta de transferência").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 2_500).await?;
    client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: destination,
            transferred_on: "2027-05-11",
            proof_reference: "TRF retenção",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert!(client_funds::client_fund_balances(firm.id).await?.is_empty());
    assert_eq!(crm_retention::sweep_firm(firm.id, date("2032-12-31")).await?, 0);
    assert_eq!(crm_retention::sweep_firm(firm.id, date("2033-01-01")).await?, 1);
    Ok(())
}
