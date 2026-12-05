use app::config::filesystems::CASE_EXPENSE_RECEIPTS_DISK;
use app::models::{Contact, Firm, FirmUser, LegalCase, User};
use app::seeders;
use app::services::{case_expenses, finance};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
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
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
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
    let bytes = b"%PDF-1.7\nfixture\n%%EOF";
    let token = query!("SELECT gen_random_uuid()::text")
        .scalar::<String>()
        .await?
        .unwrap();
    let key = format!("case-expenses/{firm_id}/{expense_id}/{token}.enc");
    let data_key = Encrypter::generate_key(Cipher::Aes256Gcm);
    let data_encrypter = Encrypter::new(data_key.as_bytes(), Cipher::Aes256Gcm)?;
    let ciphertext = data_encrypter.encrypt(hex::encode(bytes))?.into_bytes();
    storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?.put(&key, ciphertext).await?;
    let name = laravel::crypt::encrypt_string("nota fiscal.pdf")?;
    let encrypted_data_key = laravel::crypt::encrypt_string(&data_key)?;
    let checksum = hex::encode(sha2::Sha256::digest(bytes));
    let size = bytes.len() as i64;
    Ok(query!("INSERT INTO case_expense_receipts (firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted) VALUES ({firm_id},{expense_id},{key},{checksum},{size},'application/pdf',{name},{encrypted_data_key}) RETURNING id")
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

#[test]
fn receipt_download_filename_is_safe_and_uses_the_detected_extension() {
    let disposition = case_expenses::receipt_content_disposition("../relatório\r\n悪意.exe", "application/pdf");
    assert!(disposition.starts_with("attachment; filename=\""));
    assert!(disposition.contains("filename*=UTF-8''relat%C3%B3rio%E6%82%AA%E6%84%8F.pdf"));
    assert!(!disposition.contains("\r"));
    assert!(!disposition.contains("\n"));
    assert!(!disposition.contains(".exe"));
    assert!(disposition.ends_with(".pdf"));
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
    let stored = storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?.get(&receipt.1).await?;
    assert!(!stored.starts_with(b"%PDF-"));
    assert!(!String::from_utf8_lossy(&stored).contains("comprovante"));
    app.get(format!("/storage/{}", receipt.1)).await.assert_status(404);
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.expense.receipt_added' AND subject_id={receipt.0}")
            .scalar::<serde_json::Value>()
            .await?,
        Some(json!({"kind":"receipt","expense_id":expense_id}))
    );
    Ok(())
}

#[laravel::test]
async fn receipt_accepts_ten_mib_and_rejects_one_byte_over(app: Application) -> laravel::Result<()> {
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
    let mut ten_mib = vec![b'x'; 10 * 1024 * 1024];
    ten_mib[..8].copy_from_slice(b"%PDF-1.7");
    app.post(format!("/erp/financeiro/despesas/{expense_id}/comprovantes"))
        .acting_as(&admin)
        .attach("receipt", Attachment::from_data(ten_mib, "dez-megabytes.pdf"))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT size_bytes FROM case_expense_receipts WHERE firm_id={firm.id} AND expense_id={expense_id}")
            .scalar::<i64>()
            .await?,
        Some(10 * 1024 * 1024)
    );
    let mut too_large = vec![b'x'; 10 * 1024 * 1024 + 1];
    too_large[..8].copy_from_slice(b"%PDF-1.7");
    app.post(format!("/erp/financeiro/despesas/{expense_id}/comprovantes"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach("receipt", Attachment::from_data(too_large, "grande-demais.pdf"))
        .await
        .assert_status(422);
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_receipts WHERE firm_id={firm.id} AND expense_id={expense_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    Ok(())
}

#[laravel::test]
async fn failed_receipt_metadata_write_cleans_the_private_object(app: Application) -> laravel::Result<()> {
    use laravel::stream::TryStreamExt;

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
    query!("CREATE FUNCTION reject_case_receipt_audit() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN IF NEW.action='finance.expense.receipt_added' THEN RAISE EXCEPTION 'forced receipt audit failure'; END IF; RETURN NEW; END;
    $$").statement().await?;
    query!("CREATE TRIGGER reject_case_receipt_audit BEFORE INSERT ON activity_log FOR EACH ROW EXECUTE FUNCTION reject_case_receipt_audit()")
        .statement().await?;
    app.post(format!("/erp/financeiro/despesas/{expense_id}/comprovantes"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach(
            "receipt",
            Attachment::from_data(b"%PDF-1.7\ncleanup\n".to_vec(), "cleanup.pdf"),
        )
        .await
        .assert_status(500);
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_receipts WHERE firm_id={firm.id} AND expense_id={expense_id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    let disk = storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?;
    assert!(disk.all_files("").try_collect::<Vec<_>>().await?.is_empty());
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
    let expense_id_2 = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    let titles_before = query!("SELECT count(*) FROM finance_titles WHERE firm_id={firm.id}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    let missing = case_expenses::request_reimbursement(
        firm.id,
        &[expense_id, expense_id_2],
        "2027-05-10",
        admin_member,
        admin.id,
    )
    .await
    .unwrap_err();
    let missing_message = format!("{missing:?}");
    assert!(missing_message.contains(&expense_id.to_string()));
    assert!(missing_message.contains(&expense_id_2.to_string()));
    assert!(missing_message.contains("comprovante"));
    assert_eq!(
        query!("SELECT count(*) FROM finance_titles WHERE firm_id={firm.id}")
            .scalar::<i64>()
            .await?,
        Some(titles_before)
    );
    let response = app
        .post("/erp/financeiro/despesas/reembolsos")
        .acting_as(&admin)
        .header("accept", "application/json")
        .json(json!({"expense_ids":[expense_id,expense_id_2],"due_on":"2027-05-10"}))
        .await;
    response.assert_status(422);
    let body = response.text().to_owned();
    assert!(body.contains(&expense_id.to_string()));
    assert!(body.contains(&expense_id_2.to_string()));
    let receipt_id = add_receipt(firm.id, expense_id).await?;
    let queue = case_expenses::list_unbilled_reimbursable(firm.id, client_id).await?;
    assert_eq!(queue.iter().map(|item| item.id).collect::<Vec<_>>(), vec![expense_id]);
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    assert!(
        case_expenses::list_unbilled_reimbursable(firm.id, client_id)
            .await?
            .is_empty()
    );
    let title = query!(
        "SELECT description,amount_cents,due_on::text FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}"
    )
    .select_one_as::<(Encrypted<String>, i64, String)>()
    .await?
    .unwrap();
    assert_eq!(title.0.as_str(), "Reembolso de despesas — Ref. 04/2027");
    assert_eq!(title.1, 12_345);
    assert_eq!(title.2, "2027-05-10");
    assert_eq!(
        query!("SELECT multa_bps,encargos_mode,contratual_monthly_bps FROM finance_title_charges WHERE firm_id={firm.id} AND title_id={title_id}")
            .select_one_as::<(i32, String, Option<i32>)>()
            .await?,
        Some((0, "legal".into(), None))
    );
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
    add_receipt(firm.id, expense_id).await?;
    let unbilled = case_expenses::list_unbilled_reimbursable(firm.id, legal_case.contact_id.unwrap()).await?;
    assert_eq!(unbilled.len(), 1);
    assert_eq!(unbilled[0].amount_cents, "9345");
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
async fn cancelled_reimbursement_title_reopens_expenses_for_rebilling(app: Application) -> laravel::Result<()> {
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
    add_receipt(firm.id, expense_id).await?;
    let first_title =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    finance::cancel_title(firm.id, first_title, "Solicitação cancelada", admin.id).await?;
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("registrada")
    );
    assert_eq!(
        query!("SELECT funding_state FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("adiantada_escritorio_pendente")
    );
    assert_eq!(query!("SELECT active FROM case_expense_title_links WHERE firm_id={firm.id} AND expense_id={expense_id} AND title_id={first_title}").scalar::<bool>().await?, Some(false));
    let second_title =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-20", admin_member, admin.id).await?;
    assert_ne!(first_title, second_title);
    assert_eq!(query!("SELECT count(*) FROM case_expense_title_links WHERE firm_id={firm.id} AND expense_id={expense_id} AND active").scalar::<i64>().await?, Some(1));
    Ok(())
}

#[laravel::test]
async fn undoing_quitado_reopens_expense_for_partial_and_open_titles(app: Application) -> laravel::Result<()> {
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
    query!("UPDATE case_expenses SET amount_cents=10000 WHERE firm_id={firm.id} AND id={expense_id}")
        .update()
        .await?;
    add_receipt(firm.id, expense_id).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    let account_id = account(firm.id, &admin).await?;
    let first_entry = finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 6000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-05-10",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let first_settlement =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={first_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let second_entry = finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 4000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-05-11",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let second_settlement =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={second_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("reembolsada")
    );
    finance::undo_title_settlement(firm.id, second_settlement, admin_member, admin.id, "2027-05-12").await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("parcial")
    );
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("em_reembolso")
    );
    assert_eq!(
        query!("SELECT funding_state FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("adiantada_escritorio_pendente")
    );
    finance::undo_title_settlement(firm.id, first_settlement, admin_member, admin.id, "2027-05-13").await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("em_reembolso")
    );
    Ok(())
}

#[laravel::test]
async fn opposing_receipt_splits_unpaid_expense_share_from_client_liability(app: Application) -> laravel::Result<()> {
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
    query!("UPDATE case_expenses SET amount_cents=10000 WHERE firm_id={firm.id} AND id={expense_id}")
        .update()
        .await?;
    add_receipt(firm.id, expense_id).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    let account_id = account(firm.id, &admin).await?;
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 6000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-05-10",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let firm_entry_id = case_expenses::opponent_reimbursement(
        firm.id,
        expense_id,
        account_id,
        7000,
        "2027-05-11",
        admin_member,
        admin.id,
    )
    .await?;
    let split = query!("SELECT amount_cents,firm_cents,client_cents,firm_entry_id,client_entry_id FROM case_expense_opponent_reimbursements WHERE firm_id={firm.id} AND expense_id={expense_id}")
        .select_one_as::<(i64,i64,i64,i64,Option<i64>)>().await?.unwrap();
    assert_eq!((split.0, split.1, split.2), (7000, 4000, 3000));
    assert_eq!(Some(split.3), Some(firm_entry_id));
    assert!(split.4.is_some());
    assert_eq!(query!("SELECT c.code,e.amount_cents FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm.id} AND e.id={firm_entry_id}")
        .select_one_as::<(String,i64)>().await?,Some(("reembolso_despesas".to_owned(),4000)));
    let liability_entry = split.4.unwrap();
    assert_eq!(query!("SELECT c.code,c.nature,e.amount_cents FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm.id} AND e.id={liability_entry}")
        .select_one_as::<(String,String,i64)>().await?,Some(("valores_terceiros".to_owned(),"passivo_terceiros".to_owned(),3000)));
    assert_eq!(query!("SELECT sum(principal_cents) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?,Some(10000));
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
    let fully_client_paid = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    query!("UPDATE case_expenses SET amount_cents=10000 WHERE firm_id={firm.id} AND id={fully_client_paid}")
        .update()
        .await?;
    add_receipt(firm.id, fully_client_paid).await?;
    let client_title =
        case_expenses::request_reimbursement(firm.id, &[fully_client_paid], "2027-05-20", admin_member, admin.id)
            .await?;
    finance::settle_title(
        firm.id,
        client_title,
        finance::NewSettlement {
            account_id,
            principal_cents: 10000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-05-20",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    case_expenses::opponent_reimbursement(
        firm.id,
        fully_client_paid,
        account_id,
        7000,
        "2027-05-21",
        admin_member,
        admin.id,
    )
    .await?;
    assert_eq!(query!("SELECT firm_cents,client_cents FROM case_expense_opponent_reimbursements WHERE firm_id={firm.id} AND expense_id={fully_client_paid}")
        .select_one_as::<(i64,i64)>().await?,Some((0,7000)));
    Ok(())
}

#[laravel::test]
async fn shared_title_settlements_allocate_oldest_expense_first(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup(&app).await?;
    let category_id = category(firm.id, "custas_adiantadas").await?;
    let oldest = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    let newer = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    query!(
        "UPDATE case_expenses SET amount_cents=10000,incurred_on='2027-04-01' WHERE firm_id={firm.id} AND id={oldest}"
    )
    .update()
    .await?;
    query!(
        "UPDATE case_expenses SET amount_cents=10000,incurred_on='2027-04-02' WHERE firm_id={firm.id} AND id={newer}"
    )
    .update()
    .await?;
    add_receipt(firm.id, oldest).await?;
    add_receipt(firm.id, newer).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[newer, oldest], "2027-05-10", admin_member, admin.id).await?;
    let account_id = account(firm.id, &admin).await?;
    let opponent_entry =
        case_expenses::opponent_reimbursement(firm.id, newer, account_id, 3_000, "2027-05-10", admin_member, admin.id)
            .await?;
    let opponent_settlement =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={opponent_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(
        query!("SELECT expense_id,amount_cents,source FROM case_expense_settlement_allocations WHERE firm_id={firm.id} AND settlement_id={opponent_settlement}")
            .select_one_as::<(i64,i64,String)>().await?,
        Some((newer, 3_000, "opposing_party".to_owned())),
    );
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 15000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-05-10",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let allocations = query!("SELECT expense_id,sum(amount_cents)::bigint FROM case_expense_settlement_allocations WHERE firm_id={firm.id} GROUP BY expense_id ORDER BY expense_id")
        .select_as::<(i64,i64)>().await?;
    assert_eq!(allocations, vec![(oldest, 10000), (newer, 8000)]);
    case_expenses::opponent_reimbursement(firm.id, newer, account_id, 7000, "2027-05-11", admin_member, admin.id)
        .await?;
    assert_eq!(query!("SELECT firm_cents,client_cents FROM case_expense_opponent_reimbursements WHERE firm_id={firm.id} AND expense_id={newer} ORDER BY id DESC LIMIT 1")
        .select_one_as::<(i64,i64)>().await?,Some((2000,5000)));
    assert_eq!(query!("SELECT sum(principal_cents) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?,Some(20000));
    Ok(())
}

#[laravel::test]
async fn client_and_opposing_settlements_on_one_title_commit_without_deadlock(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup(&app).await?;
    let category_id = category(firm.id, "custas_adiantadas").await?;
    let account_id = account(firm.id, &admin).await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    query!("UPDATE case_expenses SET amount_cents=10000 WHERE firm_id={firm.id} AND id={expense_id}")
        .update()
        .await?;
    add_receipt(firm.id, expense_id).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    let client_settlement = finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 4_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-05-11",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    );
    let opposing_settlement = case_expenses::opponent_reimbursement(
        firm.id,
        expense_id,
        account_id,
        4_000,
        "2027-05-11",
        admin_member,
        admin.id,
    );
    let (client_result, opposing_result) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(client_settlement, opposing_settlement)
    })
    .await
    .expect("client and opposing settlements must not deadlock");
    assert!(client_result.is_ok(), "client settlement failed: {client_result:?}");
    assert!(
        opposing_result.is_ok(),
        "opposing settlement failed: {opposing_result:?}"
    );
    assert_eq!(
        query!("SELECT sum(principal_cents) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL")
            .scalar::<i64>().await?, Some(8_000),
    );
    assert_eq!(
        query!("SELECT source,sum(amount_cents)::bigint FROM case_expense_settlement_allocations WHERE firm_id={firm.id} AND title_id={title_id} GROUP BY source ORDER BY source")
            .select_as::<(String,i64)>().await?,
        vec![("client".to_owned(), 4_000), ("opposing_party".to_owned(), 4_000)],
    );
    Ok(())
}

#[laravel::test]
async fn mixed_client_reimbursement_batch_is_rejected_without_creating_a_title(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup(&app).await?;
    let second_client =
        create!(Contact::factory() { firm_id: firm.id, contact_type: "client", name: "Outra cliente" }).await?;
    let second_case =
        create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(second_client.id), title: "Outro processo" })
            .await?;
    let category_id = category(firm.id, "custas_adiantadas").await?;
    let first = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    let second = expense(
        firm.id,
        &admin,
        second_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    add_receipt(firm.id, first).await?;
    add_receipt(firm.id, second).await?;
    let titles_before = query!("SELECT count(*) FROM finance_titles WHERE firm_id={firm.id}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    let error = case_expenses::request_reimbursement(firm.id, &[first, second], "2027-05-10", admin_member, admin.id)
        .await
        .unwrap_err();
    assert!(format!("{error:?}").contains("único cliente"));
    assert_eq!(
        query!("SELECT count(*) FROM finance_titles WHERE firm_id={firm.id}")
            .scalar::<i64>()
            .await?,
        Some(titles_before)
    );
    Ok(())
}

#[laravel::test]
async fn expense_lookup_and_invoice_queue_find_eligible_rows_behind_five_hundred_ineligible_rows(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, client_id) = setup(&app).await?;
    let category_id = category(firm.id, "custas_adiantadas").await?;
    let oldest = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2020-01-01",
            amount_cents: 10_000,
            category_id,
            description: "Despesa antiga",
            supplier: None,
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2020-01-01"),
            payment_account_id: None,
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let encrypted = laravel::crypt::encrypt_string("Despesa mais nova sem recibo")?;
    query!("INSERT INTO case_expenses (firm_id,legal_case_id,incurred_on,amount_cents,category_id,description_encrypted,reimbursable,funding_state,paid_on,created_by)
        SELECT {firm.id},{legal_case.id},DATE '2022-01-01'+g,10000,{category_id},{encrypted},TRUE,'adiantada_escritorio_pendente',DATE '2022-01-01',{admin_member}
        FROM generate_series(1,500) g").insert().await?;
    let one = case_expenses::one(firm.id, oldest).await?;
    assert_eq!(one.description, "Despesa antiga");
    assert_eq!(one.incurred_on, "2020-01-01");
    let first_page = case_expenses::list(firm.id, admin.id, None, None, None, None, 1).await?;
    assert_eq!(first_page.items.len(), 100);
    assert_eq!(first_page.total, 501);
    assert_eq!(first_page.total_cents, "5010000");
    let last_page = case_expenses::list(firm.id, admin.id, None, None, None, None, 6).await?;
    assert_eq!(last_page.items.len(), 1);
    assert_eq!(last_page.items[0].id, oldest);
    add_receipt(firm.id, oldest).await?;
    let queue = case_expenses::list_unbilled_reimbursable(firm.id, client_id).await?;
    assert_eq!(queue.iter().map(|row| row.id).collect::<Vec<_>>(), vec![oldest]);
    let title = case_expenses::request_reimbursement(firm.id, &[oldest], "2027-05-10", admin_member, admin.id).await?;
    assert!(
        case_expenses::list_unbilled_reimbursable(firm.id, client_id)
            .await?
            .is_empty()
    );
    assert_eq!(
        case_expenses::one(firm.id, oldest).await?.reimbursement_title_id,
        Some(title)
    );
    Ok(())
}

#[laravel::test]
async fn update_and_cancel_recheck_finance_permission_after_locking_a_paid_expense(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, supervised, legal_case, admin_member, _) = setup(&app).await?;
    let category_id = category(firm.id, "custas_adiantadas").await?;
    let account_id = account(firm.id, &admin).await?;
    let expense_id = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-20",
            amount_cents: 2500,
            category_id,
            description: "Despesa paga",
            supplier: None,
            reimbursable: false,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-04-20"),
            payment_account_id: Some(account_id),
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let supervised_member = member(firm.id, supervised.id).await?;
    let update_error = case_expenses::update(
        firm.id,
        expense_id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-20",
            amount_cents: 2500,
            category_id,
            description: "Tentativa sem permissão",
            supplier: None,
            reimbursable: false,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-04-20"),
            payment_account_id: None,
            created_by: supervised_member,
            audit_user_id: supervised.id,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(update_error.status().as_u16(), 403);
    let cancel_error = case_expenses::cancel(
        firm.id,
        expense_id,
        "Tentativa sem permissão",
        supervised_member,
        supervised.id,
    )
    .await
    .unwrap_err();
    assert_eq!(cancel_error.status().as_u16(), 403);
    assert_eq!(
        query!("SELECT amount_cents,status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .select_one_as::<(i64, String)>()
            .await?,
        Some((2500, "registrada".to_owned()))
    );
    Ok(())
}

#[laravel::test]
async fn reversed_standalone_and_title_linked_opposing_entries_leave_all_sums(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, client_id) = setup(&app).await?;
    let category_id = category(firm.id, "custas_adiantadas").await?;
    let account_id = account(firm.id, &admin).await?;
    let standalone = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    add_receipt(firm.id, standalone).await?;
    let standalone_entry = case_expenses::opponent_reimbursement(
        firm.id,
        standalone,
        account_id,
        3000,
        "2027-04-28",
        admin_member,
        admin.id,
    )
    .await?;
    finance::reverse_entry(
        firm.id,
        standalone_entry,
        "Correção do recebimento",
        admin_member,
        admin.id,
        "2027-04-29",
    )
    .await?;
    assert_eq!(
        case_expenses::one(firm.id, standalone).await?.opponent_reimbursed_cents,
        "0"
    );
    assert_eq!(
        case_expenses::list_unbilled_reimbursable(firm.id, client_id)
            .await?
            .iter()
            .find(|row| row.id == standalone)
            .unwrap()
            .amount_cents,
        "12345"
    );
    assert_eq!(query!("SELECT COALESCE(sum(CASE WHEN e.direction='entrada' THEN e.amount_cents ELSE -e.amount_cents END),0)::bigint FROM finance_entries e WHERE e.firm_id={firm.id} AND (e.id={standalone_entry} OR e.reverses_entry_id={standalone_entry})")
        .scalar::<i64>().await?,Some(0));

    let linked = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    add_receipt(firm.id, linked).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[linked], "2027-05-10", admin_member, admin.id).await?;
    let linked_entry =
        case_expenses::opponent_reimbursement(firm.id, linked, account_id, 3000, "2027-05-01", admin_member, admin.id)
            .await?;
    let settlement_id =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={linked_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    finance::undo_title_settlement(firm.id, settlement_id, admin_member, admin.id, "2027-05-02").await?;
    assert_eq!(query!("SELECT COALESCE(sum(a.amount_cents),0)::bigint FROM case_expense_settlement_allocations a JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id WHERE a.firm_id={firm.id} AND a.expense_id={linked} AND s.reversed_by_entry_id IS NULL")
        .scalar::<i64>().await?,Some(0));
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={linked}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("em_reembolso")
    );
    case_expenses::opponent_reimbursement(firm.id, linked, account_id, 3000, "2027-05-03", admin_member, admin.id)
        .await?;
    assert_eq!(query!("SELECT sum(firm_cents) FROM case_expense_opponent_reimbursements op WHERE op.firm_id={firm.id} AND op.expense_id={linked} AND op.firm_entry_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_entries r WHERE r.firm_id=op.firm_id AND r.reverses_entry_id=op.firm_entry_id)")
        .scalar::<i64>().await?,Some(3000));
    assert_eq!(query!("SELECT sum(principal_cents) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?,Some(3000));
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
    let receipt_id = add_receipt(firm.id, expense_id).await?;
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
    let second_receipt = add_receipt(firm.id, expense_id).await?;
    assert!(
        query!("DELETE FROM case_expense_receipts WHERE firm_id={firm.id} AND id={second_receipt}")
            .delete()
            .await
            .is_err()
    );
    case_expenses::cancel(firm.id, expense_id, "Despesa inválida", admin_member, admin.id).await?;
    assert!(!case_expenses::has_active_payment_entry(firm.id, expense_id).await?);
    let current_entry = query!("SELECT entry_id FROM case_expense_payment_links p WHERE p.firm_id={firm.id} AND p.expense_id={expense_id} ORDER BY entry_id DESC LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    let reversal_description = query!(
        "SELECT e.description FROM finance_entries e WHERE e.firm_id={firm.id} AND e.reverses_entry_id={current_entry}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    assert_eq!(reversal_description.as_str(), "Estorno de despesa");
    let cancellation_reason =
        query!("SELECT cancellation_reason_encrypted FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert_eq!(cancellation_reason.as_str(), "Despesa inválida");
    assert!(
        query!("DELETE FROM case_expense_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .statement()
            .await
            .is_err()
    );
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_receipts WHERE firm_id={firm.id} AND expense_id={expense_id}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    assert!(query!("TRUNCATE case_expense_receipts").statement().await.is_err());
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
    let (firm, admin, supervised, legal_case, _, client_id) = setup(&app).await?;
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
        .assert_header_contains("content-disposition", "filename*=UTF-8''nota%20fiscal.pdf")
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
    app::models::CaseMember::add(firm.id, sealed_case.id, admin.id, Some(admin.id)).await?;
    let hidden = case_expenses::list(firm.id, supervised.id, None, Some(client_id), None, None, 1).await?;
    assert!(hidden.items.is_empty());
    assert_eq!(hidden.total, 0);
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
    app.get(format!("/erp/financeiro/comprovantes/{receipt_id}"))
        .acting_as(&admin)
        .await
        .assert_ok();
    assert_eq!(query!("SELECT count(*) FROM sealed_case_views WHERE firm_id={firm.id} AND legal_case_id={sealed_case.id} AND user_id={admin.id} AND surface='case_expense_receipt'")
        .scalar::<i64>().await?, Some(1));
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

#[laravel::test(app=previous_key_app)]
async fn receipt_data_key_rotation_keeps_ciphertext_and_download_uses_current_key(
    app: Application,
) -> laravel::Result<()> {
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
    let stored_row = query!(
        "SELECT storage_key,data_key_encrypted FROM case_expense_receipts WHERE firm_id={firm.id} AND id={receipt_id}"
    )
    .select_one_as::<(String, Encrypted<String>)>()
    .await?
    .unwrap();
    let data_key = stored_row.1.as_str().to_owned();
    let file_before = storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?.get(&stored_row.0).await?;
    let previous_wrapper = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string(&data_key)?;
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.case_expense_key_rotation='on'")
            .statement()
            .await?;
        tx.query("UPDATE case_expense_receipts SET data_key_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(previous_wrapper)
            .bind(firm.id)
            .bind(receipt_id)
            .update()
            .await?;
        Ok(())
    })
    .await?;

    app.command("sealed:rotate-keys").await.assert_successful();

    let wrapped =
        query!("SELECT data_key_encrypted FROM case_expense_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    let current_key = app.config().app.key.as_deref().unwrap();
    let current_only = Encrypter::new(current_key, Cipher::Aes256Cbc)?.decrypt_string(&wrapped)?;
    assert_eq!(current_only, data_key);
    let file_after = storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?.get(&stored_row.0).await?;
    assert_eq!(file_after, file_before);
    let encrypted_text = std::str::from_utf8(&file_after).unwrap();
    let encoded_pdf: String = Encrypter::new(current_only.as_bytes(), Cipher::Aes256Gcm)?.decrypt(encrypted_text)?;
    assert_eq!(hex::decode(encoded_pdf).unwrap(), b"%PDF-1.7\nfixture\n%%EOF");
    let (downloaded, _, _) = case_expenses::download_receipt(firm.id, receipt_id).await?;
    assert_eq!(downloaded, b"%PDF-1.7\nfixture\n%%EOF");
    Ok(())
}

#[laravel::test]
async fn contact_merge_keeps_expense_and_reimbursement_title_links_consistent(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, source_client_id) = setup(&app).await?;
    let target = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "client",
        name: "Cliente de destino",
    })
    .await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category(firm.id, "custas_adiantadas").await?,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    add_receipt(firm.id, expense_id).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;

    app::services::contact_merge::merge(&admin, firm.id, source_client_id, target.id).await?;

    assert_eq!(
        query!("SELECT contact_id FROM legal_cases WHERE firm_id={firm.id} AND id={legal_case.id}")
            .scalar::<i64>()
            .await?,
        Some(target.id)
    );
    assert_eq!(
        query!("SELECT contact_id FROM finance_title_links WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?,
        Some(target.id)
    );
    assert!(query!("SELECT EXISTS(SELECT 1 FROM case_expense_title_links WHERE firm_id={firm.id} AND expense_id={expense_id} AND title_id={title_id} AND active)")
        .scalar::<bool>().await?.unwrap_or(false));
    assert_eq!(case_expenses::one(firm.id, expense_id).await?.status, "em_reembolso");
    Ok(())
}

#[laravel::test]
async fn client_erasure_retains_expense_and_reimbursement_title(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, client_id) = setup(&app).await?;
    query!(
        "UPDATE legal_cases SET status='closed',closed_on='2020-01-01' WHERE firm_id={firm.id} AND id={legal_case.id}"
    )
    .update()
    .await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category(firm.id, "custas_adiantadas").await?,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    add_receipt(firm.id, expense_id).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;

    assert_eq!(
        app::services::crm_retention::sweep_firm(firm.id, date(2025, 1, 2)).await?,
        1
    );

    assert!(
        query!("SELECT anonymized_at IS NOT NULL FROM contacts WHERE firm_id={firm.id} AND id={client_id}")
            .scalar::<bool>()
            .await?
            .unwrap_or(false)
    );
    assert!(query!("SELECT EXISTS(SELECT 1 FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id} AND status='em_reembolso')")
        .scalar::<bool>().await?.unwrap_or(false));
    assert!(
        query!("SELECT EXISTS(SELECT 1 FROM finance_titles WHERE firm_id={firm.id} AND id={title_id})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false)
    );
    assert!(query!("SELECT NOT EXISTS(SELECT 1 FROM finance_title_links WHERE firm_id={firm.id} AND title_id={title_id} AND contact_id IS NOT NULL)")
        .scalar::<bool>().await?.unwrap_or(false));
    Ok(())
}
