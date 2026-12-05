use app::models::{Contact, Firm, FirmUser, LegalCase, User};
use app::seeders;
use app::services::{case_expenses, finance};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;
use sha2::Digest;

const OLD_KEY: &str = "fin-prev-key-1234567890123456789";

fn previous_key_app() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

async fn setup(app: &Application) -> laravel::Result<(Firm, User, User, LegalCase, i64, i64)> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin").await?;
    let supervised = user("supervisionado").await?;
    let client = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "client",
        name: "Cliente de teste",
    })
    .await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(client.id),
        title: "Caso de despesas",
    })
    .await?;
    let admin_member = member(firm.id, admin.id).await?;
    Ok((firm, admin, supervised, legal_case, admin_member, client.id))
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

async fn category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code={code}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn account(firm_id: i64, admin: &User) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta de despesas",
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

async fn expense(
    firm_id: i64,
    admin: &User,
    case_id: i64,
    category_id: i64,
    funding: &str,
    reimbursable: bool,
) -> laravel::Result<i64> {
    case_expenses::create(
        firm_id,
        case_expenses::NewExpense {
            legal_case_id: case_id,
            incurred_on: "2027-04-10",
            amount_cents: 12_345,
            category_id,
            description: "Custas de diligência",
            supplier: Some("Cartório"),
            reimbursable,
            funding_state: funding,
            paid_on: (funding != "paga_pelo_cliente").then_some("2027-04-10"),
            payment_account_id: None,
            created_by: member(firm_id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await
}

async fn add_receipt(firm_id: i64, expense_id: i64) -> laravel::Result<i64> {
    let key = format!("case-expenses/{firm_id}/{expense_id}/fixture.pdf");
    storage::put(&key, b"%PDF-1.7\nfixture\n%%EOF".to_vec()).await?;
    let name = laravel::crypt::encrypt_string("nota fiscal.pdf")?;
    Ok(query!("INSERT INTO case_expense_receipts (firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted) VALUES ({firm_id},{expense_id},{key},'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',22,'application/pdf',{name}) RETURNING id")
        .insert_returning_id().await?.unwrap())
}

#[test]
fn receipt_magic_and_size_are_checked_from_bytes() {
    assert_eq!(case_expenses::receipt_mime(b"%PDF-1.7\n"), Some("application/pdf"));
    assert_eq!(case_expenses::receipt_mime(&[0xff, 0xd8, 0xff, 0]), Some("image/jpeg"));
    assert_eq!(case_expenses::receipt_mime(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
    assert_eq!(case_expenses::receipt_mime(b"not a PDF"), None);
    assert!(case_expenses::receipt_size_valid(1));
    assert!(case_expenses::receipt_size_valid(10 * 1024 * 1024));
    assert!(!case_expenses::receipt_size_valid(0));
    assert!(!case_expenses::receipt_size_valid(10 * 1024 * 1024 + 1));
}

#[laravel::test]
async fn receipt_upload_rejects_fake_signatures_and_stores_valid_files(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, _, _) = setup(&app).await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category(firm.id, "custas_adiantadas").await?,
        "paga_pelo_cliente",
        false,
    )
    .await?;
    app.post(format!("/erp/financeiro/despesas/{expense_id}/comprovantes"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach(
            "receipt",
            Attachment::from_data(b"not really a pdf".to_vec(), "fraude.pdf"),
        )
        .await
        .assert_status(422);
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_receipts WHERE firm_id={firm.id} AND expense_id={expense_id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );

    let pdf = b"%PDF-1.7\ncomprovante\n%%EOF".to_vec();
    app.post(format!("/erp/financeiro/despesas/{expense_id}/comprovantes"))
        .acting_as(&admin)
        .attach("receipt", Attachment::from_data(pdf.clone(), "nota fiscal.pdf"))
        .await
        .assert_redirect();
    let receipt = query!("SELECT id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted AS original_name FROM case_expense_receipts WHERE firm_id={firm.id} AND expense_id={expense_id}")
        .select_one_as::<(i64,String,String,i64,String,Encrypted<String>)>()
        .await?
        .unwrap();
    assert!(
        receipt
            .1
            .starts_with(&format!("case-expenses/{}/{expense_id}/", firm.id))
    );
    assert!(!receipt.1.contains("nota fiscal"));
    assert_eq!(receipt.2, hex::encode(sha2::Sha256::digest(&pdf)));
    assert_eq!(receipt.3, pdf.len() as i64);
    assert_eq!(receipt.4, "application/pdf");
    assert_eq!(receipt.5.as_str(), "nota fiscal.pdf");
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.expense.receipt_added' AND subject_id={receipt.0}")
            .scalar::<serde_json::Value>()
            .await?,
        Some(json!({"kind":"receipt","expense_id":expense_id}))
    );
    Ok(())
}

#[laravel::test]
async fn expenses_can_be_edited_cancelled_but_never_deleted(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup(&app).await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category(firm.id, "custas_adiantadas").await?,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    let cipher = query!("SELECT description_encrypted FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!cipher.contains("Custas de diligência"));
    let updated = case_expenses::update(
        firm.id,
        expense_id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-11",
            amount_cents: 15_000,
            category_id: category(firm.id, "custas_adiantadas").await?,
            description: "Despesa atualizada",
            supplier: Some("Fornecedor atualizado"),
            reimbursable: false,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-04-11"),
            payment_account_id: None,
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(updated.is_ok());
    assert!(
        case_expenses::cancel(firm.id, expense_id, "Lançamento duplicado", admin_member, admin.id)
            .await
            .is_ok()
    );
    assert!(
        query!("DELETE FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .statement()
            .await
            .is_err()
    );
    let audit = query!("SELECT action,metadata FROM activity_log WHERE firm_id={firm.id} AND subject_type='CaseExpense' AND subject_id={expense_id} ORDER BY id")
        .select_as::<(String,serde_json::Value)>().await?;
    assert_eq!(
        audit.iter().map(|row| row.0.as_str()).collect::<Vec<_>>(),
        vec![
            "finance.expense.created",
            "finance.expense.updated",
            "finance.expense.cancelled"
        ]
    );
    assert_eq!(audit[0].1, json!({"kind":"expense"}));
    assert!(audit.iter().all(|row| row.1 == json!({"kind":"expense"})));
    Ok(())
}

#[laravel::test]
async fn reimbursement_requires_receipts_creates_title_and_finishes_on_settlement(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, client_id) = setup(&app).await?;
    let category_id = category(firm.id, "custas_adiantadas").await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    let missing = case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id)
        .await
        .unwrap_err();
    let missing_message = format!("{missing:?}");
    assert!(missing_message.contains(&expense_id.to_string()));
    assert!(missing_message.contains("comprovante"));
    let receipt_id = add_receipt(firm.id, expense_id).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    let title = query!("SELECT description,amount_cents FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
        .select_one_as::<(Encrypted<String>, i64)>()
        .await?
        .unwrap();
    assert_eq!(title.0.as_str(), "Reembolso de despesas — Ref. 04/2027");
    assert_eq!(title.1, 12_345);
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.expense.reimbursement_requested' AND subject_id={title_id}")
            .scalar::<serde_json::Value>()
            .await?,
        Some(json!({"kind":"reembolso","expense_ids":[expense_id]}))
    );
    assert_eq!(
        query!("SELECT contact_id FROM finance_title_links WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?,
        Some(client_id)
    );
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("em_reembolso")
    );
    assert!(
        query!("DELETE FROM case_expense_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .statement()
            .await
            .is_err()
    );
    let account_id = account(firm.id, &admin).await?;
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 12_345,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-05-10",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("reembolsada")
    );
    assert_eq!(
        query!("SELECT funding_state FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("adiantada_escritorio_ja_reembolsada")
    );
    Ok(())
}

#[laravel::test]
async fn opponent_reimbursement_uses_income_for_advance_and_liability_for_client_money(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup(&app).await?;
    let expense_category = category(firm.id, "custas_adiantadas").await?;
    let account_id = account(firm.id, &admin).await?;
    for (funding, expected_category) in [
        ("adiantada_escritorio_pendente", "reembolso_despesas"),
        ("paga_pelo_cliente", "valores_terceiros"),
        ("adiantada_escritorio_ja_reembolsada", "valores_terceiros"),
    ] {
        let expense_id = expense(firm.id, &admin, legal_case.id, expense_category, funding, false).await?;
        let entry_id = case_expenses::opponent_reimbursement(
            firm.id,
            expense_id,
            account_id,
            12_345,
            "2027-05-01",
            admin_member,
            admin.id,
        )
        .await?;
        let row = query!("SELECT e.direction,c.code,c.nature,e.amount_cents FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm.id} AND e.id={entry_id}")
            .select_one_as::<(String,String,String,i64)>().await?.unwrap();
        assert_eq!(row.0, "entrada");
        assert_eq!(row.1, expected_category);
        assert_eq!(row.3, 12_345);
        assert_eq!(
            row.2,
            if expected_category == "valores_terceiros" {
                "passivo_terceiros"
            } else {
                "receita"
            }
        );
        assert_eq!(
            query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.expense.opponent_reimbursed' AND subject_id={expense_id}")
                .scalar::<serde_json::Value>()
                .await?,
            Some(json!({"kind":"opponent_reimbursement","entry_id":entry_id}))
        );
    }
    Ok(())
}

#[laravel::test]
async fn opponent_receipt_settles_open_client_title_once_without_double_charge(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup(&app).await?;
    let category_id = category(firm.id, "custas_adiantadas").await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    add_receipt(firm.id, expense_id).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    let account_id = account(firm.id, &admin).await?;
    let entry_id = case_expenses::opponent_reimbursement(
        firm.id,
        expense_id,
        account_id,
        12_345,
        "2027-05-01",
        admin_member,
        admin.id,
    )
    .await?;
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.expense.opponent_reimbursed' AND subject_id={expense_id}")
            .scalar::<serde_json::Value>()
            .await?,
        Some(json!({"kind":"opponent_reimbursement","entry_id":entry_id,"title_id":title_id}))
    );
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
    assert_eq!(query!("SELECT count(*) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND entry_id={entry_id}").scalar::<i64>().await?, Some(1));
    assert_eq!(query!("SELECT count(*) FROM finance_entries WHERE firm_id={firm.id} AND reverses_entry_id IS NULL AND id={entry_id}").scalar::<i64>().await?, Some(1));
    assert_eq!(query!("SELECT sum(principal_cents) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(12_345));
    Ok(())
}

#[laravel::test]
async fn partial_opposing_reimbursement_is_subtracted_from_later_client_title(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup(&app).await?;
    let category_id = category(firm.id, "custas_adiantadas").await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    let account_id = account(firm.id, &admin).await?;
    case_expenses::opponent_reimbursement(
        firm.id,
        expense_id,
        account_id,
        3_000,
        "2027-04-28",
        admin_member,
        admin.id,
    )
    .await?;
    let unbilled = case_expenses::list_unbilled_reimbursable(firm.id, legal_case.contact_id.unwrap()).await?;
    assert_eq!(unbilled.len(), 1);
    assert_eq!(unbilled[0].amount_cents, "9345");
    add_receipt(firm.id, expense_id).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    assert_eq!(
        query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<i64>()
            .await?,
        Some(9_345)
    );
    Ok(())
}

#[laravel::test]
async fn paying_an_advanced_expense_records_competence_entry(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup(&app).await?;
    let account_id = account(firm.id, &admin).await?;
    let category_id = category(firm.id, "custas_adiantadas").await?;
    let expense_id = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-20",
            amount_cents: 2_500,
            category_id,
            description: "Custas pagas",
            supplier: None,
            reimbursable: false,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-05-02"),
            payment_account_id: Some(account_id),
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let row = query!("SELECT e.direction,e.amount_cents,e.occurred_on::text,e.competence_month::text,l.legal_case_id FROM finance_entries e JOIN finance_entry_links l ON l.firm_id=e.firm_id AND l.entry_id=e.id WHERE e.firm_id={firm.id} AND l.legal_case_id={legal_case.id}")
        .select_one_as::<(String,i64,String,String,i64)>().await?.unwrap();
    assert_eq!(
        row,
        (
            "saida".to_owned(),
            2_500,
            "2027-05-02".to_owned(),
            "2027-04-01".to_owned(),
            legal_case.id
        )
    );
    assert!(
        query!("SELECT EXISTS(SELECT 1 FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false)
    );
    Ok(())
}

#[laravel::test]
async fn editing_and_cancelling_a_paid_expense_preserves_append_only_ledger_history(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup(&app).await?;
    let account_id = account(firm.id, &admin).await?;
    let category_id = category(firm.id, "custas_adiantadas").await?;
    let expense_id = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-20",
            amount_cents: 2_500,
            category_id,
            description: "Custas pagas",
            supplier: None,
            reimbursable: false,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-05-02"),
            payment_account_id: Some(account_id),
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let original_entry =
        query!("SELECT entry_id FROM case_expense_payment_links WHERE firm_id={firm.id} AND expense_id={expense_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    case_expenses::update(
        firm.id,
        expense_id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-21",
            amount_cents: 3_000,
            category_id,
            description: "Custas corrigidas",
            supplier: None,
            reimbursable: false,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-05-03"),
            payment_account_id: None,
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert!(query!("SELECT EXISTS(SELECT 1 FROM finance_entries WHERE firm_id={firm.id} AND reverses_entry_id={original_entry})")
        .scalar::<bool>().await?.unwrap_or(false));
    assert_eq!(
        query!("SELECT amount_cents FROM finance_entries e JOIN case_expense_payment_links p ON p.firm_id=e.firm_id AND p.entry_id=e.id WHERE p.firm_id={firm.id} AND p.expense_id={expense_id} AND NOT EXISTS(SELECT 1 FROM finance_entries r WHERE r.firm_id=e.firm_id AND r.reverses_entry_id=e.id)")
            .scalar::<i64>().await?,
        Some(3_000)
    );
    case_expenses::cancel(firm.id, expense_id, "Despesa inválida", admin_member, admin.id).await?;
    assert!(!case_expenses::has_active_payment_entry(firm.id, expense_id).await?);
    assert_eq!(
        query!("SELECT count(*) FROM finance_entries WHERE firm_id={firm.id} AND reverses_entry_id IS NOT NULL")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    Ok(())
}

#[laravel::test]
async fn case_visibility_permissions_and_receipt_download_headers_are_enforced(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, supervised, legal_case, _, _) = setup(&app).await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category(firm.id, "custas_adiantadas").await?,
        "paga_pelo_cliente",
        false,
    )
    .await?;
    let receipt_id = add_receipt(firm.id, expense_id).await?;
    app.get(format!("/erp/juridico/cases/{}/despesas", legal_case.id))
        .acting_as(&supervised)
        .await
        .assert_ok();
    app.post("/erp/financeiro/despesas")
        .acting_as(&supervised)
        .json(json!({
            "legal_case_id": legal_case.id,
            "incurred_on": "2027-04-15",
            "amount_brl": "25,00",
            "category_id": category(firm.id, "custas_adiantadas").await?,
            "description": "Despesa da advogada supervisionada",
            "reimbursable": false,
            "funding_state": "paga_pelo_cliente"
        }))
        .await
        .assert_redirect();
    app.get(format!("/erp/financeiro/comprovantes/{receipt_id}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_header("x-content-type-options", "nosniff")
        .assert_header("cache-control", "private, no-store")
        .assert_header_contains("content-disposition", "attachment")
        .assert_header("content-type", "application/pdf");
    app.post("/erp/financeiro/despesas/reembolsos")
        .acting_as(&supervised)
        .json(json!({}))
        .await
        .assert_status(403);
    let active_account_id = account(firm.id, &admin).await?;
    app.post("/erp/financeiro/despesas")
        .acting_as(&supervised)
        .json(json!({
            "legal_case_id": legal_case.id,
            "category_id": category(firm.id, "custas_adiantadas").await?,
            "payment_account_id": active_account_id
        }))
        .await
        .assert_status(403);
    let foreign = create!(Firm::factory() { name: "Outro Escritório", slug: "outro-escritorio" }).await?;
    let profile_id = query!("SELECT id FROM profiles WHERE name='Administrator'")
        .scalar::<i64>()
        .await?
        .unwrap();
    create!(FirmUser {
        firm_id: foreign.id,
        user_id: admin.id,
        profile_id,
        active: true
    })
    .await?;
    let foreign_case = create!(LegalCase::factory() { firm_id: foreign.id, title: "Caso de outra empresa" }).await?;
    let foreign_client = create!(Contact::factory() { firm_id: foreign.id, contact_type: "client", name: "Cliente de outro escritório" }).await?;
    let foreign_category_id = category(foreign.id, "custas_adiantadas").await?;
    let foreign_account_id = account(foreign.id, &admin).await?;
    let foreign_expense = expense(
        foreign.id,
        &admin,
        foreign_case.id,
        category(foreign.id, "custas_adiantadas").await?,
        "paga_pelo_cliente",
        false,
    )
    .await?;
    app.get(format!("/erp/financeiro/despesas?contact_id={}", foreign_client.id))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.get(format!("/erp/juridico/cases/{}/despesas", foreign_case.id))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.post("/erp/financeiro/despesas")
        .acting_as(&admin)
        .json(json!({"legal_case_id": legal_case.id, "category_id": foreign_category_id}))
        .await
        .assert_status(404);
    app.post("/erp/financeiro/despesas")
        .acting_as(&admin)
        .json(json!({"legal_case_id": legal_case.id, "category_id": category(firm.id, "custas_adiantadas").await?, "payment_account_id": foreign_account_id}))
        .await
        .assert_status(404);
    app.put(format!("/erp/financeiro/despesas/{foreign_expense}"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(404);
    let foreign_receipt = add_receipt(foreign.id, foreign_expense).await?;
    app.get(format!("/erp/financeiro/comprovantes/{foreign_receipt}"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.post(format!(
        "/erp/financeiro/despesas/{expense_id}/reembolso-parte-contraria"
    ))
    .acting_as(&admin)
    .json(json!({"account_id": foreign_account_id, "amount_brl": "10,00", "received_on": "2027-05-01"}))
    .await
    .assert_status(404);
    let mut sealed_case = LegalCase::find(legal_case.id).await?.unwrap();
    sealed_case.seal(admin.id).await?;
    app.get(format!("/erp/juridico/cases/{}/despesas", sealed_case.id))
        .acting_as(&supervised)
        .await
        .assert_status(404);
    app.get(format!("/erp/financeiro/comprovantes/{receipt_id}"))
        .acting_as(&supervised)
        .await
        .assert_status(404);
    app.post("/erp/financeiro/despesas")
        .acting_as(&supervised)
        .json(json!({"legal_case_id":sealed_case.id}))
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test(app=previous_key_app)]
async fn description_supplier_and_receipt_name_rotate_from_previous_key(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, _, _) = setup(&app).await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category(firm.id, "custas_adiantadas").await?,
        "paga_pelo_cliente",
        false,
    )
    .await?;
    let receipt_id = add_receipt(firm.id, expense_id).await?;
    let old_description = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Descrição confidencial")?;
    let old_supplier = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Fornecedor confidencial")?;
    let old_name = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Arquivo antigo.pdf")?;
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.case_expense_key_rotation='on'")
            .statement()
            .await?;
        tx.query("UPDATE case_expenses SET description_encrypted=$1,supplier_encrypted=$2 WHERE firm_id=$3 AND id=$4")
            .bind(old_description)
            .bind(old_supplier)
            .bind(firm.id)
            .bind(expense_id)
            .update()
            .await?;
        tx.query("UPDATE case_expense_receipts SET original_name_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_name)
            .bind(firm.id)
            .bind(receipt_id)
            .update()
            .await?;
        Ok(())
    })
    .await?;
    app.command("sealed:rotate-keys").await.assert_successful();
    let expense_text = query!(
        "SELECT description_encrypted,supplier_encrypted FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}"
    )
    .select_one_as::<(Encrypted<String>, Encrypted<String>)>()
    .await?
    .unwrap();
    let receipt_text =
        query!("SELECT original_name_encrypted FROM case_expense_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert!(!expense_text.0.uses_previous_key());
    assert!(!expense_text.1.uses_previous_key());
    assert_eq!(expense_text.0.as_str(), "Descrição confidencial");
    assert_eq!(expense_text.1.as_str(), "Fornecedor confidencial");
    assert!(!receipt_text.uses_previous_key());
    assert_eq!(receipt_text.as_str(), "Arquivo antigo.pdf");
    Ok(())
}
