use super::{PATH, account, category_id, member_id, new_entry, setup};
use crate::common::finance::OLD_KEY;
use app::models::User;
use app::seeders;
use app::services::finance;
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::testing::prelude::*;
use serde_json::json;

/// Rules 20 and 22: account numbers are encrypted, omitted from page data and re-wrapped after key rotation.
#[laravel::test(app = app_with_previous_key)]
async fn rule_20_account_number_is_masked_and_rotated(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let number = "123456789012";
    let old = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string(number)?;
    let account_id = query!("INSERT INTO finance_accounts (firm_id, kind, name, account_number_encrypted,
        account_number_last4, opened_on) VALUES ({firm.id}, 'banco', 'Conta protegida', {old}, '9012', '2027-04-01') RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let member = member_id(firm.id, admin.id).await?;
    let category = category_id(firm.id, "honorarios_contratuais").await?;
    let old_description = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Descrição sigilosa")?;
    let entry_id = query!(
        "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
        occurred_on, competence_month, description, created_by) VALUES ({firm.id}, {account_id}, {category},
        125, 'entrada', '2027-04-02', '2027-04-01', {old_description}, {member}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    assert_page_and_columns_hide_plaintext(&app, &admin, firm.id, [account_id, entry_id], number).await?;
    let reversal_id = finance::reverse_entry(
        firm.id,
        entry_id,
        "Motivo da chave antiga",
        member,
        admin.id,
        "2027-04-03",
    )
    .await?;
    reencrypt_reversal_reason_with_old_key(firm.id, reversal_id).await?;
    assert_short_account_number_has_no_last4(&app, &admin, firm.id).await?;
    assert_failed_account_and_csv_do_not_leak(&app, &admin, number).await;
    app.command("sealed:rotate-keys").await.assert_successful();
    assert_account_rotated(firm.id, account_id, number).await?;
    assert_entry_rotated(firm.id, entry_id, reversal_id).await?;
    Ok(())
}

async fn assert_page_and_columns_hide_plaintext(
    app: &Application,
    admin: &User,
    firm_id: i64,
    ids: [i64; 2],
    number: &str,
) -> laravel::Result<()> {
    let [account_id, entry_id] = ids;
    let page = app.get(PATH).acting_as(admin).await;
    page.assert_ok()
        .assert_inertia()
        .equals("accounts.0.account_number_last4", "9012")
        .equals("accounts.0.account_number_present", true)
        .equals("entries.0.description", "Descrição sigilosa");
    assert!(!page.text().contains(number));
    let raw =
        query!("SELECT account_number_encrypted FROM finance_accounts WHERE firm_id = {firm_id} AND id = {account_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    assert!(!raw.contains(number));
    let description_ciphertext =
        query!("SELECT description FROM finance_entries WHERE firm_id = {firm_id} AND id = {entry_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    assert!(!description_ciphertext.contains("Descrição sigilosa"));
    assert!(description_ciphertext.starts_with("eyJpdiI6"));
    Ok(())
}

async fn reencrypt_reversal_reason_with_old_key(firm_id: i64, reversal_id: i64) -> laravel::Result<()> {
    let old_reversal_reason = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Motivo da chave antiga")?;
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.finance_description_rotation='on'")
            .statement()
            .await?;
        tx.query("UPDATE finance_entries SET reversal_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_reversal_reason)
            .bind(firm_id)
            .bind(reversal_id)
            .update()
            .await?;
        Ok(())
    })
    .await
}

async fn assert_short_account_number_has_no_last4(
    app: &Application,
    admin: &User,
    firm_id: i64,
) -> laravel::Result<()> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta curta",
            bank_code: None,
            branch: None,
            account_number: Some("12345"),
            opening_balance_cents: 0,
            opened_on: "2027-04-01",
            audit_user_id: admin.id,
        },
    )
    .await?;
    let short_mask = app.get(PATH).acting_as(admin).await;
    short_mask
        .assert_ok()
        .assert_inertia()
        .equals("accounts.0.account_number_present", true)
        .equals("accounts.0.account_number_last4", serde_json::Value::Null);
    assert!(!short_mask.text().contains("12345"));
    Ok(())
}

async fn assert_failed_account_and_csv_do_not_leak(app: &Application, admin: &User, number: &str) {
    let failed = app
        .post("/erp/financeiro/contas")
        .acting_as(admin)
        .form([
            ("kind", "invalido"),
            ("name", "Conta que falhou"),
            ("account_number", number),
            ("opening_balance_brl", "0,00"),
            ("opened_on", "2027-04-01"),
        ])
        .await;
    failed.assert_redirect().assert_session_missing_input("account_number");
    assert!(!failed.text().contains(number));
    let csv = app
        .get("/erp/financeiro/livro-caixa.csv?from=2027-04&until=2027-04")
        .acting_as(admin)
        .await;
    assert!(!csv.text().contains(number));
}

async fn assert_account_rotated(firm_id: i64, account_id: i64, number: &str) -> laravel::Result<()> {
    let rotated =
        query!("SELECT account_number_encrypted FROM finance_accounts WHERE firm_id = {firm_id} AND id = {account_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert!(!rotated.uses_previous_key());
    assert_eq!(rotated.as_str(), number);
    Ok(())
}

async fn assert_entry_rotated(firm_id: i64, entry_id: i64, reversal_id: i64) -> laravel::Result<()> {
    let rotated_description =
        query!("SELECT description FROM finance_entries WHERE firm_id = {firm_id} AND id = {entry_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert!(!rotated_description.uses_previous_key());
    assert_eq!(rotated_description.as_str(), "Descrição sigilosa");
    let rotated_reason =
        query!("SELECT reversal_reason_encrypted FROM finance_entries WHERE firm_id={firm_id} AND id={reversal_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert!(!rotated_reason.uses_previous_key());
    assert_eq!(rotated_reason.as_str(), "Motivo da chave antiga");
    Ok(())
}

pub(super) fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

/// Rules 20 and 22: inactive accounts cannot receive entries or participate in transfers, even through SQL.
#[laravel::test]
async fn rule_20_inactive_accounts_reject_entry_and_transfer(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, supervised, _) = setup().await?;
    let inactive = account(firm.id, "Inativa", 0).await?;
    let active = account(firm.id, "Ativa", 0).await?;
    let category = category_id(firm.id, "honorarios_contratuais").await?;
    let member = member_id(firm.id, admin.id).await?;
    let before = new_entry(inactive, category, 100, "Antes da desativação", member, admin.id);
    let original = finance::create_entry(firm.id, before).await?;
    finance::deactivate_account(firm.id, inactive, admin.id).await?;
    finance::update_category(firm.id, category, "Honorários contratuais", false, "receita", admin.id).await?;
    let rejected = new_entry(inactive, category, 100, "Conta inativa", member, admin.id);
    assert!(finance::create_entry(firm.id, rejected).await.is_err());
    finance::reverse_entry(
        firm.id,
        original,
        "Ajuste após desativação",
        member,
        admin.id,
        "2027-04-02",
    )
    .await?;
    assert_transfer_to_inactive_rejected(firm.id, [active, inactive], [member, admin.id]).await;
    assert_only_admin_reactivates(&app, &supervised, &admin, firm.id, inactive).await?;
    assert!(
        query!(
            "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
        occurred_on, competence_month, description, created_by) VALUES ({firm.id}, {inactive}, {category},
        100, 'entrada', '2027-04-01', '2027-04-01', 'plain', {member})"
        )
        .insert()
        .await
        .is_err()
    );
    Ok(())
}

async fn assert_transfer_to_inactive_rejected(firm_id: i64, accounts: [i64; 2], actor: [i64; 2]) {
    let transfer = finance::NewTransfer {
        from_account: accounts[0],
        to_account: accounts[1],
        amount_cents: 100,
        occurred_on: "2027-04-01",
        competence_month: "2027-04-01",
        description: "Conta inativa",
        created_by: actor[0],
        audit_user_id: actor[1],
    };
    assert!(finance::transfer(firm_id, transfer).await.is_err());
}

async fn assert_only_admin_reactivates(
    app: &Application,
    supervised: &User,
    admin: &User,
    firm_id: i64,
    inactive: i64,
) -> laravel::Result<()> {
    let denied = app
        .post(format!("/erp/financeiro/contas/{inactive}/reativar"))
        .acting_as(supervised)
        .await;
    denied.assert_forbidden();
    let reactivated = app
        .post(format!("/erp/financeiro/contas/{inactive}/reativar"))
        .acting_as(admin)
        .await;
    reactivated.assert_redirect();
    assert!(
        query!("SELECT active FROM finance_accounts WHERE firm_id = {firm_id} AND id = {inactive}")
            .scalar::<bool>()
            .await?
            .unwrap()
    );
    let reactivation_audit = query!("SELECT action, metadata FROM activity_log WHERE firm_id = {firm_id} AND subject_type = 'FinanceAccount' AND subject_id = {inactive} ORDER BY id DESC LIMIT 1")
        .select_one_as::<(String, serde_json::Value)>()
        .await?
        .unwrap();
    assert_eq!(reactivation_audit.0, "finance.account.reactivated");
    assert_eq!(reactivation_audit.1, json!({}));
    Ok(())
}

/// Rule 20: the reserved transfer nature and default category codes stay immutable.
#[laravel::test]
async fn rule_20_transfer_nature_and_seeded_codes_are_immutable(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let transfer = category_id(firm.id, "transferencia_contas").await?;
    let default = category_id(firm.id, "software").await?;
    assert!(
        query!("UPDATE finance_categories SET nature = 'despesa' WHERE firm_id = {firm.id} AND id = {transfer}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("UPDATE finance_categories SET code = 'software_editado' WHERE firm_id = {firm.id} AND id = {default}")
            .update()
            .await
            .is_err()
    );
    let used_category = category_id(firm.id, "honorarios_contratuais").await?;
    let used_account = account(firm.id, "Conta categoria", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let used = new_entry(used_account, used_category, 100, "Categoria em uso", member, admin.id);
    finance::create_entry(firm.id, used).await?;
    assert!(
        query!("UPDATE finance_categories SET nature = 'despesa' WHERE firm_id = {firm.id} AND id = {used_category}")
            .update()
            .await
            .is_err()
    );
    query!("DELETE FROM finance_categories WHERE firm_id = {firm.id} AND id = {default}")
        .delete()
        .await?;
    seeders::database().await?;
    assert!(category_id(firm.id, "software").await? > 0);
    Ok(())
}
