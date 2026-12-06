use app::http::handlers::erp::finance::csv_text_cell;
use app::models::{Contact, Firm, LegalCase, ProfilePermission, User};
use app::seeders;
use app::services::{contact_merge, crm_retention, finance};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;
use serde_json::json;
use std::str::FromStr;

const PATH: &str = "/erp/financeiro";
const OLD_KEY: &str = "fin-prev-key-1234567890123456789";

async fn setup(app: &Application) -> laravel::Result<(Firm, User, User, User, User)> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = seeded_user("admin").await?;
    let autonomous = seeded_user("autonomo").await?;
    let supervised = seeded_user("supervisionado").await?;
    let collaborator = seeded_user("colaborador").await?;
    Ok((firm, admin, autonomous, supervised, collaborator))
}

async fn seeded_user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn member_id(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn grant_permission(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let permission_id = query!("SELECT id FROM permissions WHERE key = {key}")
        .scalar::<i64>()
        .await?
        .unwrap();
    if !query!("SELECT EXISTS (SELECT 1 FROM profile_permission WHERE profile_id = {profile_id} AND permission_id = {permission_id})")
        .scalar::<bool>().await?.unwrap_or(false)
    {
        create!(ProfilePermission { profile_id, permission_id }).await?;
    }
    Ok(())
}

async fn account(firm_id: i64, label: &str, opening: i64) -> laravel::Result<i64> {
    let admin = seeded_user("admin").await?;
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: label,
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: opening,
            opened_on: "2027-04-01",
            audit_user_id: admin.id,
        },
    )
    .await
}

async fn category_id(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id = {firm_id} AND code = {code}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn entry(firm_id: i64, input: finance::NewEntry<'_>) -> laravel::Result<i64> {
    finance::create_entry(firm_id, input).await
}

async fn direct_transfer_pair(
    firm_id: i64,
    accounts: [i64; 2],
    category_id: i64,
    member_id: i64,
    amounts: [i64; 2],
    second_direction: &str,
) -> laravel::Result<()> {
    let group_id = query!("SELECT gen_random_uuid()::text")
        .scalar::<String>()
        .await?
        .unwrap();
    direct_transfer_pair_with_group(
        firm_id,
        accounts,
        category_id,
        member_id,
        amounts,
        second_direction,
        &group_id,
    )
    .await
}

async fn direct_transfer_pair_with_group(
    firm_id: i64,
    accounts: [i64; 2],
    category_id: i64,
    member_id: i64,
    amounts: [i64; 2],
    second_direction: &str,
    group_id: &str,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        for (account, amount, direction) in [
            (accounts[0], amounts[0], "saida"),
            (accounts[1], amounts[1], second_direction),
        ] {
            tx.query(
                "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents,
                direction, occurred_on, competence_month, description, created_by, transfer_group_id)
                VALUES ($1, $2, $3, $4, $5, '2027-04-01', '2027-04-01', 'plain', $6, $7::uuid)",
            )
            .bind(firm_id)
            .bind(account)
            .bind(category_id)
            .bind(amount)
            .bind(direction)
            .bind(member_id)
            .bind(group_id)
            .insert()
            .await?;
        }
        tx.query("SET CONSTRAINTS finance_transfer_group_check IMMEDIATE")
            .statement()
            .await?;
        Ok(())
    })
    .await
}

/// Rule 21: the tax defaults are applied, Carnê-Leão pairs only with PF, and PF cash recognition cannot be changed.
#[laravel::test]
async fn rule_21_fiscal_checks_and_defaults(_app: Application) -> laravel::Result<()> {
    let firm = Firm::factory().create().await?;
    query!("UPDATE firms SET tax_regime = 'simples_nacional' WHERE id = {firm.id}")
        .update()
        .await?;
    let simples = query!("SELECT revenue_recognition FROM firms WHERE id = {firm.id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(simples, "caixa");
    query!("UPDATE firms SET tax_regime = 'lucro_presumido' WHERE id = {firm.id}")
        .update()
        .await?;
    let presumido = query!("SELECT revenue_recognition FROM firms WHERE id = {firm.id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(presumido, "caixa");
    query!("UPDATE firms SET tax_regime = 'lucro_real' WHERE id = {firm.id}")
        .update()
        .await?;
    let default = query!("SELECT revenue_recognition FROM firms WHERE id = {firm.id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(default, "competencia");

    assert!(
        query!("UPDATE firms SET tax_regime = 'carne_leao' WHERE id = {firm.id}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("UPDATE firms SET legal_form = 'autonomo_pf' WHERE id = {firm.id}")
            .update()
            .await
            .is_err()
    );

    query!("UPDATE firms SET legal_form = 'autonomo_pf', tax_regime = 'carne_leao' WHERE id = {firm.id}")
        .update()
        .await?;
    let locked = query!("SELECT revenue_recognition FROM firms WHERE id = {firm.id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(locked, "caixa");
    assert!(
        query!("UPDATE firms SET revenue_recognition = 'competencia' WHERE id = {firm.id}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("UPDATE firms SET tax_regime = 'simples_nacional' WHERE id = {firm.id}")
            .update()
            .await
            .is_err()
    );
    Ok(())
}

/// Rules 20 and 22: account numbers are encrypted, omitted from page data and re-wrapped after key rotation.
#[laravel::test(app = app_with_previous_key)]
async fn rule_20_account_number_is_masked_and_rotated(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup(&app).await?;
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
    let page = app.get(PATH).acting_as(&admin).await;
    page.assert_ok()
        .assert_inertia()
        .equals("accounts.0.account_number_last4", "9012")
        .equals("accounts.0.account_number_present", true)
        .equals("entries.0.description", "Descrição sigilosa");
    assert!(!page.text().contains(number));
    let raw =
        query!("SELECT account_number_encrypted FROM finance_accounts WHERE firm_id = {firm.id} AND id = {account_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    assert!(!raw.contains(number));
    let description_ciphertext =
        query!("SELECT description FROM finance_entries WHERE firm_id = {firm.id} AND id = {entry_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    assert!(!description_ciphertext.contains("Descrição sigilosa"));
    assert!(description_ciphertext.starts_with("eyJpdiI6"));
    let reversal_id = finance::reverse_entry(
        firm.id,
        entry_id,
        "Motivo da chave antiga",
        member,
        admin.id,
        "2027-04-03",
    )
    .await?;
    let old_reversal_reason = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Motivo da chave antiga")?;
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.finance_description_rotation='on'")
            .statement()
            .await?;
        tx.query("UPDATE finance_entries SET reversal_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_reversal_reason)
            .bind(firm.id)
            .bind(reversal_id)
            .update()
            .await?;
        Ok(())
    })
    .await?;
    finance::create_account(
        firm.id,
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
    let short_mask = app.get(PATH).acting_as(&admin).await;
    short_mask
        .assert_ok()
        .assert_inertia()
        .equals("accounts.0.account_number_present", true)
        .equals("accounts.0.account_number_last4", serde_json::Value::Null);
    assert!(!short_mask.text().contains("12345"));
    let failed = app
        .post("/erp/financeiro/contas")
        .acting_as(&admin)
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
        .acting_as(&admin)
        .await;
    assert!(!csv.text().contains(number));
    app.command("sealed:rotate-keys").await.assert_successful();
    let rotated =
        query!("SELECT account_number_encrypted FROM finance_accounts WHERE firm_id = {firm.id} AND id = {account_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert!(!rotated.uses_previous_key());
    assert_eq!(rotated.as_str(), number);
    let rotated_description =
        query!("SELECT description FROM finance_entries WHERE firm_id = {firm.id} AND id = {entry_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert!(!rotated_description.uses_previous_key());
    assert_eq!(rotated_description.as_str(), "Descrição sigilosa");
    let rotated_reason =
        query!("SELECT reversal_reason_encrypted FROM finance_entries WHERE firm_id={firm.id} AND id={reversal_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert!(!rotated_reason.uses_previous_key());
    assert_eq!(rotated_reason.as_str(), "Motivo da chave antiga");
    Ok(())
}

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

/// Rule 22: plain SQL updates and deletes fail, a reversal is append-only, and the original can be reversed once.
#[laravel::test]
async fn rule_22_entries_are_append_only_and_reverse_once(app: Application) -> laravel::Result<()> {
    let (firm, _, autonomous, _, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta principal", 0).await?;
    let member = member_id(firm.id, autonomous.id).await?;
    let category_id = category_id(firm.id, "honorarios_contratuais").await?;
    let id = entry(
        firm.id,
        finance::NewEntry {
            account_id,
            category_id,
            amount_cents: 2500,
            direction: "entrada",
            occurred_on: "2027-04-02",
            competence_month: "2027-04-01",
            description: "Honorário",
            contact_id: None,
            legal_case_id: None,
            created_by: member,
            audit_user_id: autonomous.id,
        },
    )
    .await?;
    assert!(
        query!("UPDATE finance_entries SET description = 'alterado' WHERE firm_id = {firm.id} AND id = {id}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("DELETE FROM finance_entries WHERE firm_id = {firm.id} AND id = {id}")
            .delete()
            .await
            .is_err()
    );
    assert!(query!("TRUNCATE finance_entries").statement().await.is_err());
    let reversal_id =
        finance::reverse_entry(firm.id, id, "Lançamento incorreto", member, autonomous.id, "2027-04-03").await?;
    let direction = query!("SELECT direction FROM finance_entries WHERE firm_id = {firm.id} AND id = {reversal_id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(direction, "saida");
    assert!(
        finance::reverse_entry(firm.id, id, "Segundo estorno", member, autonomous.id, "2027-04-04")
            .await
            .is_err()
    );
    Ok(())
}

/// Rules 20 and 22: a transfer is paired in one transaction, and account balances use integer cents.
#[laravel::test]
async fn rule_20_transfer_is_atomic_and_balance_uses_integer_cents(app: Application) -> laravel::Result<()> {
    let (firm, _, autonomous, _, _) = setup(&app).await?;
    let from = account(firm.id, "Origem", 75_000).await?;
    let to = account(firm.id, "Destino", 2_500).await?;
    let member = member_id(firm.id, autonomous.id).await?;
    let amount = 999_999_999_999_i64;
    entry(
        firm.id,
        finance::NewEntry {
            account_id: from,
            category_id: category_id(firm.id, "honorarios_contratuais").await?,
            amount_cents: amount,
            direction: "entrada",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Receita de teste",
            contact_id: None,
            legal_case_id: None,
            created_by: member,
            audit_user_id: autonomous.id,
        },
    )
    .await?;
    finance::transfer(
        firm.id,
        finance::NewTransfer {
            from_account: from,
            to_account: to,
            amount_cents: 50_000,
            occurred_on: "2027-04-02",
            competence_month: "2027-04-01",
            description: "Mover saldo",
            created_by: member,
            audit_user_id: autonomous.id,
        },
    )
    .await?;
    let balance = query!(
        "SELECT balance_cents::text FROM finance_account_balances WHERE firm_id = {firm.id} AND account_id = {from}"
    )
    .scalar::<String>()
    .await?
    .unwrap()
    .parse::<i64>()
    .unwrap();
    assert_eq!(balance, 75_000 + amount - 50_000);
    let group_count =
        query!("SELECT count(*) FROM finance_entries WHERE firm_id = {firm.id} AND transfer_group_id IS NOT NULL")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(group_count, 2);
    let transfer_category = category_id(firm.id, "transferencia_contas").await?;
    let one_sided: laravel::Result<()> = db::transaction(async |tx| {
        db::query!(
            tx,
            "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
            occurred_on, competence_month, description, created_by, transfer_group_id)
            VALUES ({firm.id}, {from}, {transfer_category}, 10, 'saida', '2027-04-03', '2027-04-01',
                'Lado único', {member}, gen_random_uuid())"
        )
        .insert()
        .await?;
        tx.query("SET CONSTRAINTS finance_transfer_group_check IMMEDIATE")
            .statement()
            .await?;
        Ok(())
    })
    .await;
    assert!(one_sided.is_err());
    let after_rollback =
        query!("SELECT count(*) FROM finance_entries WHERE firm_id = {firm.id} AND transfer_group_id IS NOT NULL")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(after_rollback, 2);
    let original_group = query!(
        "SELECT transfer_group_id::text FROM finance_entries
        WHERE firm_id = {firm.id} AND account_id = {from} AND transfer_group_id IS NOT NULL"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let (transfer_subject, transfer_metadata) = query!(
        "SELECT subject_key, metadata FROM activity_log WHERE firm_id = {firm.id} AND action = 'finance.transfer.created'"
    )
    .select_one_as::<(Option<String>, serde_json::Value)>()
    .await?
    .unwrap();
    assert_eq!(transfer_subject.as_deref(), Some(original_group.as_str()));
    assert_eq!(transfer_metadata, json!({"kind":"transferencia"}));
    let from_entry = query!(
        "SELECT id FROM finance_entries WHERE firm_id = {firm.id} AND transfer_group_id::text = {original_group} AND account_id = {from}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let to_entry = query!(
        "SELECT id FROM finance_entries WHERE firm_id = {firm.id} AND transfer_group_id::text = {original_group} AND account_id = {to}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let reversal_id = finance::reverse_entry(
        firm.id,
        from_entry,
        "Estornar transferência",
        member,
        autonomous.id,
        "2027-04-04",
    )
    .await?;
    let (reversal_subject, reversal_metadata) = query!(
        "SELECT subject_id, metadata FROM activity_log WHERE firm_id = {firm.id} AND action = 'finance.entry.reversed'"
    )
    .select_one_as::<(Option<i64>, serde_json::Value)>()
    .await?
    .unwrap();
    assert_eq!(reversal_subject, Some(reversal_id));
    assert_eq!(reversal_metadata, json!({"reverses_entry_id": from_entry}));
    let reversal_count = query!(
        "SELECT count(*) FROM finance_entries WHERE firm_id = {firm.id}
        AND reverses_entry_id IN (SELECT id FROM finance_entries WHERE firm_id = {firm.id} AND transfer_group_id::text = {original_group})"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    assert_eq!(reversal_count, 2);
    assert!(
        finance::reverse_entry(
            firm.id,
            to_entry,
            "Segundo estorno",
            member,
            autonomous.id,
            "2027-04-05"
        )
        .await
        .is_err()
    );
    let restored_balance = query!(
        "SELECT balance_cents::text FROM finance_account_balances WHERE firm_id = {firm.id} AND account_id = {from}"
    )
    .scalar::<String>()
    .await?
    .unwrap()
    .parse::<i64>()
    .unwrap();
    assert_eq!(restored_balance, 75_000 + amount);
    Ok(())
}

/// Rule 8: societies block personal expenses in both the HTTP handler and the application service; PF may record them.
#[laravel::test]
async fn rule_8_personal_expenses_are_blocked_for_societies_and_allowed_for_pf(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta", 0).await?;
    let personal = category_id(firm.id, "despesa_pessoal").await?;
    let admin_member = member_id(firm.id, admin.id).await?;
    assert!(
        entry(
            firm.id,
            finance::NewEntry {
                account_id,
                category_id: personal,
                amount_cents: 100,
                direction: "saida",
                occurred_on: "2027-04-01",
                competence_month: "2027-04-01",
                description: "Pessoal",
                contact_id: None,
                legal_case_id: None,
                created_by: admin_member,
                audit_user_id: admin.id,
            }
        )
        .await
        .is_err()
    );
    let blocked = app
        .post("/erp/financeiro/lancamentos")
        .acting_as(&admin)
        .json(json!({
            "account_id": account_id, "category_id": personal, "amount_brl": "1,00", "direction": "saida",
            "occurred_on": "2027-04-01", "competence_month": "2027-04-01", "description": "Pessoal"
        }))
        .await;
    blocked.assert_status(422);
    assert!(
        blocked
            .text()
            .contains("Despesas pessoais não podem ser lançadas nos livros da sociedade.")
    );
    assert!(query!("INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
        occurred_on, competence_month, description, created_by)
        VALUES ({firm.id}, {account_id}, {personal}, 100, 'saida', '2027-04-01', '2027-04-01', 'plain', {admin_member})")
        .insert().await.is_err());
    query!("UPDATE firms SET legal_form = 'sociedade_unipessoal' WHERE id = {firm.id}")
        .update()
        .await?;
    let solo_blocked = app
        .post("/erp/financeiro/lancamentos")
        .acting_as(&admin)
        .json(json!({
            "account_id": account_id, "category_id": personal, "amount_brl": "1,00", "direction": "saida",
            "occurred_on": "2027-04-01", "competence_month": "2027-04-01", "description": "Pessoal"
        }))
        .await;
    solo_blocked.assert_status(422);
    assert!(solo_blocked.text().contains("adiantamento de distribuição de lucros"));
    assert!(query!("INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
        occurred_on, competence_month, description, created_by)
        VALUES ({firm.id}, {account_id}, {personal}, 100, 'saida', '2027-04-01', '2027-04-01', 'plain', {admin_member})")
        .insert().await.is_err());
    query!("UPDATE firms SET legal_form = 'autonomo_pf', tax_regime = 'carne_leao', revenue_recognition = 'caixa' WHERE id = {firm.id}")
        .update().await?;
    app.get(PATH)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("personal_expense_warning", true);
    let historical_personal = entry(
        firm.id,
        finance::NewEntry {
            account_id,
            category_id: personal,
            amount_cents: 100,
            direction: "saida",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Despesa pessoal histórica PF",
            contact_id: None,
            legal_case_id: None,
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    query!("UPDATE firms SET legal_form = 'sociedade', tax_regime = 'simples_nacional' WHERE id = {firm.id}")
        .update()
        .await?;
    assert!(
        finance::reverse_entry(
            firm.id,
            historical_personal,
            "Estorno de despesa PF histórica",
            admin_member,
            admin.id,
            "2027-04-02"
        )
        .await
        .is_ok()
    );
    Ok(())
}

/// Rule 8: personal expenses, transfers and third-party liabilities do not appear in the Livro-Caixa CSV data.
#[laravel::test]
async fn rule_8_book_excludes_personal_transfer_and_third_party_categories_and_exports_csv(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup(&app).await?;
    query!("UPDATE firms SET legal_form = 'autonomo_pf', tax_regime = 'carne_leao' WHERE id = {firm.id}")
        .update()
        .await?;
    let account_id = account(firm.id, "Conta", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    for (code, direction) in [("honorarios_contratuais", "entrada"), ("despesa_pessoal", "saida")] {
        entry(
            firm.id,
            finance::NewEntry {
                account_id,
                category_id: category_id(firm.id, code).await?,
                amount_cents: 100,
                direction,
                occurred_on: "2027-04-03",
                competence_month: "2027-04-01",
                description: "Teste",
                contact_id: None,
                legal_case_id: None,
                created_by: member,
                audit_user_id: admin.id,
            },
        )
        .await?;
    }
    let passivo_category = category_id(firm.id, "valores_terceiros").await?;
    let passivo_description = laravel::crypt::encrypt_string("Teste")?;
    query!("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by)
        VALUES({firm.id},{account_id},{passivo_category},100,'entrada','2027-04-03','2027-04-01',{passivo_description},{member})")
        .insert().await?;
    entry(
        firm.id,
        finance::NewEntry {
            account_id,
            category_id: category_id(firm.id, "honorarios_contratuais").await?,
            amount_cents: 200,
            direction: "entrada",
            occurred_on: "2027-04-20",
            competence_month: "2027-03-01",
            description: "Receita pelo movimento",
            contact_id: None,
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let destination = account(firm.id, "Destino do Livro", 0).await?;
    finance::transfer(
        firm.id,
        finance::NewTransfer {
            from_account: account_id,
            to_account: destination,
            amount_cents: 100,
            occurred_on: "2027-04-03",
            competence_month: "2027-03-01",
            description: "Transferência excluída",
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let rows = finance::book(firm.id, "2027-04", "2027-04").await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].category_code, "honorarios_contratuais");
    assert_eq!(rows[0].total_cents, "300");
    let csv = app
        .get("/erp/financeiro/livro-caixa.csv?from=2027-04&until=2027-04")
        .acting_as(&admin)
        .await;
    csv.assert_ok().assert_download("livro-caixa.csv");
    let csv_text = csv.text();
    assert!(csv_text.contains("honorarios_contratuais"));
    assert!(csv_text.contains("TOTAL DE ENTRADAS"));
    assert!(!csv_text.contains("despesa_pessoal"));
    assert!(!csv_text.contains("valores_terceiros"));
    assert!(!csv_text.contains("transferencia_contas"));
    Ok(())
}

/// Rule 7: only administrators receive finance permissions by default; every route checks them and foreign ids return 404.
#[laravel::test]
async fn finance_permissions_and_cross_firm_ids_are_enforced(app: Application) -> laravel::Result<()> {
    let (firm, admin, autonomous, supervised, collaborator) = setup(&app).await?;
    let account_id = account(firm.id, "Conta de RBAC", 0).await?;
    let category = category_id(firm.id, "honorarios_contratuais").await?;
    let member = member_id(firm.id, admin.id).await?;
    let entry_id = entry(
        firm.id,
        finance::NewEntry {
            account_id,
            category_id: category,
            amount_cents: 100,
            direction: "entrada",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Teste RBAC",
            contact_id: None,
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    for user in [&autonomous, &supervised, &collaborator] {
        app.get(PATH).acting_as(user).await.assert_status(403);
        app.post(format!("{PATH}/contas"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.patch(format!("{PATH}/contas/{account_id}"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.post(format!("{PATH}/categorias"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.patch(format!("{PATH}/categorias/{category}"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.post(format!("{PATH}/lancamentos"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.post(format!("{PATH}/lancamentos/{entry_id}/estornos"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.post(format!("{PATH}/transferencias"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.patch(format!("{PATH}/configuracoes"))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(403);
        app.get("/erp/financeiro/livro-caixa?from=2027-04&until=2027-04")
            .acting_as(user)
            .await
            .assert_status(403);
        app.get("/erp/financeiro/livro-caixa?from=bad&until=bad")
            .acting_as(user)
            .await
            .assert_status(403);
        app.get("/erp/financeiro/livro-caixa.csv?from=2027-04&until=2027-04")
            .acting_as(user)
            .await
            .assert_status(403);
        app.get("/erp/financeiro/livro-caixa.csv?from=bad&until=bad")
            .acting_as(user)
            .await
            .assert_status(403);
    }
    let other = Firm::factory().create().await?;
    let other_account = account(other.id, "Outra firma", 0).await?;
    let other_category = category_id(other.id, "aluguel").await?;
    let fee_category = category_id(other.id, "honorarios_contratuais").await?;
    let other_contact = create!(Contact::factory() { firm_id: other.id, name: "Contato externo" }).await?;
    let other_case = create!(LegalCase::factory() { firm_id: other.id, title: "Processo externo" }).await?;
    let other_member = query!(
        "INSERT INTO firm_user (firm_id, user_id, profile_id, active)
        SELECT {other.id}, {admin.id}, id, true FROM profiles WHERE name = 'Administrator' RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let other_entry = query!(
        "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents,
        direction, occurred_on, competence_month, description, created_by)
        VALUES ({other.id}, {other_account}, {fee_category}, 100, 'entrada', '2027-04-01',
            '2027-04-01', 'Outra firma', {other_member}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    app.patch(format!("{PATH}/contas/{other_account}"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(404);
    app.patch(format!("{PATH}/categorias/{other_category}"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/lancamentos/{other_entry}/estornos"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(404);
    // Cross-firm body references resolve before unrelated field validation.
    app.post(format!("{PATH}/lancamentos"))
        .acting_as(&admin)
        .json(json!({
            "account_id": other_account, "category_id": fee_category, "amount_brl": "1.23",
            "direction": "invalid", "occurred_on": "bad", "competence_month": "bad", "description": ""
        }))
        .await
        .assert_status(404);
    for target in [
        json!({"category_id": other_category}),
        json!({"contact_id": other_contact.id}),
        json!({"legal_case_id": other_case.id}),
    ] {
        let mut body = json!({
            "account_id": account_id,
            "category_id": category,
            "amount_brl": "1,00",
            "direction": "entrada",
            "occurred_on": "2027-04-01",
            "competence_month": "2027-04-01",
            "description": "Referência válida"
        });
        for (key, value) in target.as_object().unwrap() {
            body[key] = value.clone();
        }
        app.post(format!("{PATH}/lancamentos"))
            .acting_as(&admin)
            .json(body)
            .await
            .assert_status(404);
    }
    app.post(format!("{PATH}/lancamentos"))
        .acting_as(&admin)
        .json(json!({
            "account_id": "malformed", "category_id": other_category, "amount_brl": "bad",
            "direction": "invalid", "occurred_on": "bad", "competence_month": "bad", "description": ""
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/transferencias"))
        .acting_as(&admin)
        .json(json!({
            "from_account_id": other_account, "to_account_id": 1, "amount_brl": "1.23",
            "occurred_on": "bad", "competence_month": "bad", "description": ""
        }))
        .await
        .assert_status(404);
    let _ = firm;
    Ok(())
}

/// Rule 22 audit: activity metadata contains the entry kind and ids only, never cents or description text.
#[laravel::test]
async fn rule_22_activity_metadata_excludes_money_and_descriptions(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta", 0).await?;
    let category_id = category_id(firm.id, "honorarios_contratuais").await?;
    app.post("/erp/financeiro/lancamentos")
        .acting_as(&admin)
        .json(json!({
            "account_id": account_id, "category_id": category_id, "amount_brl": "9.876.543,21",
            "direction": "entrada", "occurred_on": "2027-04-01", "competence_month": "2027-04-01",
            "description": "Texto confidencial do lançamento"
        }))
        .await
        .assert_redirect();
    let metadata =
        query!("SELECT metadata FROM activity_log WHERE firm_id = {firm.id} AND action = 'finance.entry.created'")
            .scalar::<serde_json::Value>()
            .await?
            .unwrap();
    assert_eq!(metadata, json!({"kind":"entrada"}));
    Ok(())
}

/// Rule 22: failed finance audit inserts roll back account, category and fiscal-profile writes.
#[laravel::test]
async fn rule_22_finance_settings_roll_back_when_audit_fails(app: Application) -> laravel::Result<()> {
    let (firm, _admin, _, _, _) = setup(&app).await?;
    let invalid_actor = i64::MAX;
    let initial_accounts = query!("SELECT count(*) FROM finance_accounts WHERE firm_id = {firm.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert!(
        finance::create_account(
            firm.id,
            finance::NewAccount {
                kind: "banco",
                name: "Não deve persistir",
                bank_code: None,
                branch: None,
                account_number: None,
                opening_balance_cents: 0,
                opened_on: "2027-04-01",
                audit_user_id: invalid_actor,
            }
        )
        .await
        .is_err()
    );
    assert_eq!(
        query!("SELECT count(*) FROM finance_accounts WHERE firm_id = {firm.id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        initial_accounts
    );

    assert!(
        finance::create_category(
            firm.id,
            "rollback_category",
            "Não deve persistir",
            "despesa",
            invalid_actor
        )
        .await
        .is_err()
    );
    assert!(
        !query!(
            "SELECT EXISTS (SELECT 1 FROM finance_categories WHERE firm_id = {firm.id} AND code = 'rollback_category')"
        )
        .scalar::<bool>()
        .await?
        .unwrap()
    );

    let category = category_id(firm.id, "honorarios_contratuais").await?;
    assert!(
        finance::update_category(
            firm.id,
            category,
            "Nome não deve persistir",
            true,
            "receita",
            invalid_actor
        )
        .await
        .is_err()
    );
    assert_eq!(
        query!("SELECT name FROM finance_categories WHERE firm_id = {firm.id} AND id = {category}")
            .scalar::<String>()
            .await?
            .unwrap(),
        "Honorários contratuais"
    );

    assert!(
        finance::update_fiscal_profile(
            firm.id,
            "sociedade_unipessoal",
            "simples_nacional",
            "caixa",
            false,
            invalid_actor,
        )
        .await
        .is_err()
    );
    assert_eq!(
        query!("SELECT legal_form FROM firms WHERE id = {firm.id}")
            .scalar::<String>()
            .await?
            .unwrap(),
        "sociedade"
    );

    let account_id = account(firm.id, "Conta com auditoria", 0).await?;
    assert!(
        finance::deactivate_account(firm.id, account_id, invalid_actor)
            .await
            .is_err()
    );
    assert!(
        query!("SELECT active FROM finance_accounts WHERE firm_id = {firm.id} AND id = {account_id}")
            .scalar::<bool>()
            .await?
            .unwrap()
    );
    Ok(())
}

/// Rule 20 model: each newly created firm receives its own stable set of finance categories.
#[laravel::test]
async fn rule_20_new_firms_seed_categories_by_firm(_app: Application) -> laravel::Result<()> {
    let one = Firm::factory().create().await?;
    let two = Firm::factory().create().await?;
    let count = query!("SELECT count(*) FROM finance_categories WHERE firm_id = {one.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let other_count = query!("SELECT count(*) FROM finance_categories WHERE firm_id = {two.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert_eq!(count, 18);
    assert_eq!(other_count, 18);
    for code in ["sucumbencia_pendente_rateio", "sucumbencia_devida_advogado"] {
        assert_eq!(
            query!("SELECT count(*) FROM finance_categories WHERE firm_id={one.id} AND code={code} AND nature='passivo_terceiros'")
                .scalar::<i64>().await?,
            Some(1)
        );
        assert_eq!(
            query!("SELECT count(*) FROM finance_categories WHERE firm_id={two.id} AND code={code} AND nature='passivo_terceiros'")
                .scalar::<i64>().await?,
            Some(1)
        );
    }
    Ok(())
}

/// Rule 21: the HTTP settings route forces PF to caixa even when a stale competence value is submitted.
#[laravel::test]
async fn rule_21_http_settings_forces_cash_recognition_for_pf(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup(&app).await?;
    app.patch("/erp/financeiro/configuracoes")
        .acting_as(&admin)
        .json(json!({
            "legal_form": "sociedade",
            "tax_regime": "lucro_real",
            "revenue_recognition": "caixa"
        }))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT revenue_recognition FROM firms WHERE id = {firm.id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("caixa")
    );
    app.patch("/erp/financeiro/configuracoes")
        .acting_as(&admin)
        .json(json!({
            "legal_form": "autonomo_pf",
            "tax_regime": "carne_leao",
            "revenue_recognition": "competencia"
        }))
        .await
        .assert_redirect();
    let (legal_form, tax_regime, recognition) =
        query!("SELECT legal_form, tax_regime, revenue_recognition FROM firms WHERE id = {firm.id}")
            .select_one_as::<(String, String, String)>()
            .await?
            .unwrap();
    assert_eq!(
        (legal_form.as_str(), tax_regime.as_str(), recognition.as_str()),
        ("autonomo_pf", "carne_leao", "caixa")
    );
    Ok(())
}

/// Rules 8 and 20: pt-BR money parsing is strict, while large cent values stay exact through Inertia serialization.
#[laravel::test]
async fn rule_20_pt_br_parser_and_large_cents_are_exact(app: Application) -> laravel::Result<()> {
    assert_eq!(finance::parse_brl_cents("1.234,56"), Some(123_456));
    assert_eq!(finance::parse_brl_cents("1234"), Some(123_400));
    assert_eq!(finance::parse_brl_cents("1,2"), Some(120));
    assert_eq!(finance::parse_brl_cents("1.23"), None);
    assert_eq!(finance::parse_brl_cents("12.34,56"), None);
    assert_eq!(finance::parse_brl_cents("1,234"), None);
    assert_eq!(finance::parse_brl_cents("1,"), None);
    assert_eq!(finance::parse_brl_cents("9.999.999.999,99"), Some(999_999_999_999));
    assert_eq!(
        finance::parse_brl_cents("90.071.992.547.409,93"),
        Some(9_007_199_254_740_993)
    );

    let (firm, admin, _, _, _) = setup(&app).await?;
    account(firm.id, "Saldo acima de 2^53", 9_007_199_254_740_993).await?;
    app.get(PATH)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("accounts.0.opening_balance_cents", "9007199254740993")
        .equals("accounts.0.balance_cents", "9007199254740993");
    Ok(())
}

/// Rule 20: every exported text cell neutralizes formula prefixes before CSV quoting.
#[laravel::test]
async fn rule_20_csv_formula_prefixes_are_neutralized(app: Application) -> laravel::Result<()> {
    for prefix in ['=', '+', '-', '@', '\t', '\r'] {
        assert_eq!(csv_text_cell(&format!("{prefix}value")), format!("\"'{prefix}value\""));
    }
    let (firm, admin, _, _, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta CSV", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let category_id = finance::create_category(firm.id, "formula", "=2+2", "receita", admin.id).await?;
    entry(
        firm.id,
        finance::NewEntry {
            account_id,
            category_id,
            amount_cents: 100,
            direction: "entrada",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "CSV",
            contact_id: None,
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let csv = app
        .get("/erp/financeiro/livro-caixa.csv?from=2027-04&until=2027-04")
        .acting_as(&admin)
        .await;
    assert!(csv.text().contains("\"'=2+2\""));
    Ok(())
}

/// Rules 20 and 22: inactive accounts cannot receive entries or participate in transfers, even through SQL.
#[laravel::test]
async fn rule_20_inactive_accounts_reject_entry_and_transfer(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, supervised, _) = setup(&app).await?;
    let inactive = account(firm.id, "Inativa", 0).await?;
    let active = account(firm.id, "Ativa", 0).await?;
    let category = category_id(firm.id, "honorarios_contratuais").await?;
    let member = member_id(firm.id, admin.id).await?;
    let original = entry(
        firm.id,
        finance::NewEntry {
            account_id: inactive,
            category_id: category,
            amount_cents: 100,
            direction: "entrada",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Antes da desativação",
            contact_id: None,
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    finance::deactivate_account(firm.id, inactive, admin.id).await?;
    finance::update_category(firm.id, category, "Honorários contratuais", false, "receita", admin.id).await?;
    assert!(
        finance::create_entry(
            firm.id,
            finance::NewEntry {
                account_id: inactive,
                category_id: category,
                amount_cents: 100,
                direction: "entrada",
                occurred_on: "2027-04-01",
                competence_month: "2027-04-01",
                description: "Conta inativa",
                contact_id: None,
                legal_case_id: None,
                created_by: member,
                audit_user_id: admin.id,
            }
        )
        .await
        .is_err()
    );
    finance::reverse_entry(
        firm.id,
        original,
        "Ajuste após desativação",
        member,
        admin.id,
        "2027-04-02",
    )
    .await?;
    assert!(
        finance::transfer(
            firm.id,
            finance::NewTransfer {
                from_account: active,
                to_account: inactive,
                amount_cents: 100,
                occurred_on: "2027-04-01",
                competence_month: "2027-04-01",
                description: "Conta inativa",
                created_by: member,
                audit_user_id: admin.id,
            }
        )
        .await
        .is_err()
    );
    let denied = app
        .post(format!("/erp/financeiro/contas/{inactive}/reativar"))
        .acting_as(&supervised)
        .await;
    denied.assert_forbidden();
    let reactivated = app
        .post(format!("/erp/financeiro/contas/{inactive}/reativar"))
        .acting_as(&admin)
        .await;
    reactivated.assert_redirect();
    assert!(
        query!("SELECT active FROM finance_accounts WHERE firm_id = {firm.id} AND id = {inactive}")
            .scalar::<bool>()
            .await?
            .unwrap()
    );
    let reactivation_audit = query!("SELECT action, metadata FROM activity_log WHERE firm_id = {firm.id} AND subject_type = 'FinanceAccount' AND subject_id = {inactive} ORDER BY id DESC LIMIT 1")
        .select_one_as::<(String, serde_json::Value)>()
        .await?
        .unwrap();
    assert_eq!(reactivation_audit.0, "finance.account.reactivated");
    assert_eq!(reactivation_audit.1, json!({}));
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

/// Rule 20: the reserved transfer nature and default category codes stay immutable.
#[laravel::test]
async fn rule_20_transfer_nature_and_seeded_codes_are_immutable(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup(&app).await?;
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
    entry(
        firm.id,
        finance::NewEntry {
            account_id: used_account,
            category_id: used_category,
            amount_cents: 100,
            direction: "entrada",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Categoria em uso",
            contact_id: None,
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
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

/// Rule 23: merging a CRM contact reassigns its finance link while preserving the append-only entry.
#[laravel::test]
async fn rule_23_contact_merge_moves_finance_entry_link(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup(&app).await?;
    let source = create!(Contact::factory() { firm_id: firm.id, name: "Contato origem" }).await?;
    let target = create!(Contact::factory() { firm_id: firm.id, name: "Contato destino" }).await?;
    let account_id = account(firm.id, "Conta CRM", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let entry_id = entry(
        firm.id,
        finance::NewEntry {
            account_id,
            category_id: category_id(firm.id, "honorarios_contratuais").await?,
            amount_cents: 1500,
            direction: "entrada",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Vínculo CRM",
            contact_id: Some(source.id),
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    contact_merge::merge(&admin, firm.id, source.id, target.id).await?;
    let linked_contact =
        query!("SELECT contact_id FROM finance_entry_links WHERE firm_id = {firm.id} AND entry_id = {entry_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(linked_contact, target.id);
    assert_eq!(
        query!("SELECT count(*) FROM finance_entries WHERE firm_id = {firm.id} AND id = {entry_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        1
    );
    Ok(())
}

/// Rule 23 and LGPD art. 16, I: lead erasure waits for the shared financial retention date.
#[laravel::test]
async fn rule_23_erasing_lead_keeps_finance_entry_and_removes_link(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup(&app).await?;
    let lead = create!(Contact::factory() { firm_id: firm.id, name: "Lead para eliminar" }).await?;
    query!(
        "INSERT INTO opportunities(firm_id,contact_id,title,stage_id,status,lost_at,loss_reason)
        SELECT {firm.id},{lead.id},'Atendimento encerrado',id,kind,'2027-04-01 12:00+00','preco'
        FROM funnel_stages WHERE firm_id={firm.id} AND kind='lost' ORDER BY position LIMIT 1"
    )
    .insert()
    .await?;
    let account_id = account(firm.id, "Conta retenção", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let entry_id = entry(
        firm.id,
        finance::NewEntry {
            account_id,
            category_id: category_id(firm.id, "honorarios_contratuais").await?,
            amount_cents: 2200,
            direction: "entrada",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Registro retido",
            contact_id: Some(lead.id),
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert!(!crm_retention::request_erasure(firm.id, lead.id, admin.id).await?);
    assert_eq!(
        crm_retention::sweep_firm(firm.id, Date::from_str("2033-01-01").unwrap()).await?,
        1
    );
    assert_eq!(
        query!("SELECT count(*) FROM finance_entries WHERE firm_id = {firm.id} AND id = {entry_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        1
    );
    assert_eq!(
        query!("SELECT count(*) FROM finance_entry_links WHERE firm_id = {firm.id} AND entry_id = {entry_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    Ok(())
}

/// Rule 7 and the sealed-case view policy: hidden linked cases return 404 on write and display no identifier on reads.
#[laravel::test]
async fn rule_7_finance_links_obey_sealed_case_visibility(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, supervised, _) = setup(&app).await?;
    grant_permission(firm.id, supervised.id, "finance.view").await?;
    grant_permission(firm.id, supervised.id, "finance.manage").await?;
    let mut legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Título sigiloso de teste",
        case_number: "3000001-22.2027.8.26.0100",
    })
    .await?;
    legal_case.seal(admin.id).await?;
    let account_id = account(firm.id, "Conta sigilosa", 0).await?;
    let category = category_id(firm.id, "honorarios_contratuais").await?;
    let created = app
        .post("/erp/financeiro/lancamentos")
        .acting_as(&admin)
        .json(json!({
            "account_id": account_id,
            "category_id": category,
            "amount_brl": "12,34",
            "direction": "entrada",
            "occurred_on": "2027-04-01",
            "competence_month": "2027-04-01",
            "description": "Caso 3000001-22.2027.8.26.0100",
            "legal_case_id": legal_case.id
        }))
        .await;
    created.assert_redirect();
    assert_eq!(query!("SELECT count(*) FROM sealed_case_views WHERE firm_id = {firm.id} AND legal_case_id = {legal_case.id} AND user_id = {admin.id} AND surface = 'finance_entry_link'")
        .scalar::<i64>().await?.unwrap(), 1);

    // Make this administrator finance-only for the read assertion: no allow-list or global case visibility.
    query!("DELETE FROM case_members WHERE firm_id = {firm.id} AND legal_case_id = {legal_case.id} AND user_id = {admin.id}")
        .delete()
        .await?;
    query!("DELETE FROM profile_permission WHERE profile_id = (SELECT profile_id FROM firm_user WHERE firm_id = {firm.id} AND user_id = {admin.id})
        AND permission_id = (SELECT id FROM permissions WHERE key = 'law.cases.all.view')")
        .delete()
        .await?;

    let denied_link = app
        .post("/erp/financeiro/lancamentos")
        .acting_as(&supervised)
        .json(json!({
            "account_id": account_id,
            "category_id": category,
            "amount_brl": "1,00",
            "direction": "entrada",
            "occurred_on": "2027-04-02",
            "competence_month": "2027-04-01",
            "description": "Sem acesso",
            "legal_case_id": legal_case.id
        }))
        .await;
    denied_link.assert_status(404);

    for case_id in [legal_case.id, i64::MAX] {
        let malformed_payload = app
            .post("/erp/financeiro/lancamentos")
            .acting_as(&supervised)
            .json(json!({
                "account_id": account_id,
                "category_id": category,
                "amount_brl": "not money",
                "direction": "invalid",
                "occurred_on": "bad",
                "competence_month": "bad",
                "description": "",
                "legal_case_id": case_id
            }))
            .await;
        malformed_payload.assert_status(404);
    }

    let page = app.get(PATH).acting_as(&admin).await;
    page.assert_ok()
        .assert_inertia()
        .equals("entries.0.case_reference", "Processo restrito")
        .equals("entries.0.description", "Processo restrito")
        .missing("entries.0.legal_case_id");
    assert!(!page.text().contains("3000001-22.2027.8.26.0100"));
    assert!(!page.text().contains("Título sigiloso de teste"));
    let csv = app
        .get("/erp/financeiro/livro-caixa.csv?from=2027-04&until=2027-04")
        .acting_as(&admin)
        .await;
    csv.assert_ok();
    assert!(!csv.text().contains("3000001-22.2027.8.26.0100"));
    assert!(!csv.text().contains("Caso 3000001-22.2027.8.26.0100"));
    Ok(())
}

#[laravel::test]
async fn reserved_client_and_sucumbencia_liabilities_reject_manual_entries(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta de categoria reservada", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    for code in [
        "valores_terceiros",
        "honorarios_sucumbencia",
        "sucumbencia_pendente_rateio",
        "sucumbencia_devida_advogado",
    ] {
        let error = finance::create_entry(
            firm.id,
            finance::NewEntry {
                account_id,
                category_id: category_id(firm.id, code).await?,
                amount_cents: 100,
                direction: "saida",
                occurred_on: "2027-04-01",
                competence_month: "2027-04-01",
                description: "Entrada manual bloqueada",
                contact_id: None,
                legal_case_id: None,
                created_by: member,
                audit_user_id: admin.id,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.status(), 422, "reserved category: {code}");
    }
    let custom_liability = query!("INSERT INTO finance_categories(firm_id,code,name,nature) VALUES ({firm.id},'custom_client_fund_liability','Passivo personalizado de terceiros','passivo_terceiros') RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let error = finance::create_entry(
        firm.id,
        finance::NewEntry {
            account_id,
            category_id: custom_liability,
            amount_cents: 100,
            direction: "saida",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Passivo de terceiros bloqueado",
            contact_id: None,
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.status(), 422, "custom third-party liability category");
    Ok(())
}

/// Rules 20 and 22: direct SQL cannot create an ungrouped transfer or an invalid transfer pair.
#[laravel::test]
async fn rule_22_database_rejects_invalid_transfer_groups(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup(&app).await?;
    let from = account(firm.id, "Origem SQL", 0).await?;
    let to = account(firm.id, "Destino SQL", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let transfer_category = category_id(firm.id, "transferencia_contas").await?;
    assert!(
        query!(
            "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents,
        direction, occurred_on, competence_month, description, created_by)
        VALUES ({firm.id}, {from}, {transfer_category}, 100, 'saida', '2027-04-01', '2027-04-01', 'plain', {member})"
        )
        .insert()
        .await
        .is_err()
    );
    assert!(
        direct_transfer_pair(firm.id, [from, to], transfer_category, member, [100, 101], "entrada")
            .await
            .is_err()
    );
    assert!(
        direct_transfer_pair(firm.id, [from, to], transfer_category, member, [100, 100], "saida")
            .await
            .is_err()
    );
    assert!(
        direct_transfer_pair(firm.id, [from, from], transfer_category, member, [100, 100], "entrada")
            .await
            .is_err()
    );

    let group_id = finance::transfer(
        firm.id,
        finance::NewTransfer {
            from_account: from,
            to_account: to,
            amount_cents: 100,
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Transferência íntegra",
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let original_leg = query!(
        "SELECT id FROM finance_entries WHERE firm_id = {firm.id}
        AND transfer_group_id::text = {group_id} AND account_id = {from}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let mixed_group = query!("SELECT gen_random_uuid()::text")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(
        db::transaction(async |tx| {
            tx.query(
                "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents,
                direction, occurred_on, competence_month, description, created_by,
                reverses_entry_id, reversal_reason_encrypted, transfer_group_id)
                VALUES ($1, $2, $3, 100, 'entrada', '2027-04-02', '2027-04-01', 'plain', $4,
                    $5, $6, $7::uuid)",
            )
            .bind(firm.id)
            .bind(from)
            .bind(transfer_category)
            .bind(member)
            .bind(original_leg)
            .bind(laravel::crypt::encrypt_string("Estorno parcial")?)
            .bind(&mixed_group)
            .insert()
            .await?;
            tx.query(
                "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents,
                direction, occurred_on, competence_month, description, created_by, transfer_group_id)
                VALUES ($1, $2, $3, 100, 'saida', '2027-04-02', '2027-04-01', 'unrelated', $4, $5::uuid)",
            )
            .bind(firm.id)
            .bind(to)
            .bind(transfer_category)
            .bind(member)
            .bind(&mixed_group)
            .insert()
            .await?;
            tx.query("SET CONSTRAINTS finance_transfer_group_check, finance_reversal_check IMMEDIATE")
                .statement()
                .await?;
            Ok(())
        })
        .await
        .is_err()
    );
    assert!(
        db::transaction(async |tx| {
            tx.query(
                "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents,
            direction, occurred_on, competence_month, description, created_by,
            reverses_entry_id, reversal_reason_encrypted, transfer_group_id)
            VALUES ($1, $2, $3, 100, 'entrada', '2027-04-02', '2027-04-01', 'plain', $4,
                $5, $6, gen_random_uuid())",
            )
            .bind(firm.id)
            .bind(from)
            .bind(transfer_category)
            .bind(member)
            .bind(original_leg)
            .bind(laravel::crypt::encrypt_string("Estorno incompleto")?)
            .insert()
            .await?;
            tx.query("SET CONSTRAINTS finance_reversal_check IMMEDIATE")
                .statement()
                .await?;
            Ok(())
        })
        .await
        .is_err()
    );
    Ok(())
}

/// Rules 20 and 22: the unique transfer-leg constraint prevents concurrent reuse of a group UUID.
#[laravel::test]
async fn rule_22_concurrent_transfer_group_reuse_has_one_winner(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup(&app).await?;
    let from = account(firm.id, "Origem concorrente", 0).await?;
    let to = account(firm.id, "Destino concorrente", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let category = category_id(firm.id, "transferencia_contas").await?;
    let group = query!("SELECT gen_random_uuid()::text")
        .scalar::<String>()
        .await?
        .unwrap();
    let first = Box::pin(direct_transfer_pair_with_group(
        firm.id,
        [from, to],
        category,
        member,
        [250, 250],
        "entrada",
        &group,
    ));
    let second = Box::pin(direct_transfer_pair_with_group(
        firm.id,
        [from, to],
        category,
        member,
        [250, 250],
        "entrada",
        &group,
    ));
    let (one, two) = tokio::join!(first, second);
    assert_eq!(usize::from(one.is_ok()) + usize::from(two.is_ok()), 1);
    Ok(())
}

/// Rules 20 and 22: reversals preserve category, account and cents, and long reasons are rejected by the database.
#[laravel::test]
async fn rule_22_database_rejects_mismatched_reversals(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup(&app).await?;
    let first = account(firm.id, "Conta original", 0).await?;
    let second = account(firm.id, "Conta diversa", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let original_category = category_id(firm.id, "honorarios_contratuais").await?;
    let other_category = category_id(firm.id, "software").await?;
    let original_id = entry(
        firm.id,
        finance::NewEntry {
            account_id: first,
            category_id: original_category,
            amount_cents: 5_000,
            direction: "entrada",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Original",
            contact_id: None,
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    for (account_id, category_id, amount) in [
        (first, original_category, 4_999),
        (first, other_category, 5_000),
        (second, original_category, 5_000),
    ] {
        let reason = laravel::crypt::encrypt_string("Correção")?;
        assert!(
            query!(
                "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents,
            direction, occurred_on, competence_month, description, created_by, reverses_entry_id, reversal_reason_encrypted)
            VALUES ({firm.id}, {account_id}, {category_id}, {amount}, 'saida', '2027-04-02', '2027-04-01',
                'plain', {member}, {original_id}, {reason})"
            )
            .insert()
            .await
            .is_err()
        );
    }
    assert!(
        finance::reverse_entry(firm.id, original_id, &"x".repeat(161), member, admin.id, "2027-04-02")
            .await
            .is_err()
    );
    Ok(())
}

/// Rule 22: simultaneous reversals serialize on the original entry and exactly one may commit.
#[laravel::test]
async fn rule_22_simultaneous_reversals_have_one_winner(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta concorrente", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let original = entry(
        firm.id,
        finance::NewEntry {
            account_id,
            category_id: category_id(firm.id, "honorarios_contratuais").await?,
            amount_cents: 3_300,
            direction: "entrada",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Estorno concorrente",
            contact_id: None,
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let first = Box::pin(finance::reverse_entry(
        firm.id,
        original,
        "Primeira correção",
        member,
        admin.id,
        "2027-04-02",
    ));
    let second = Box::pin(finance::reverse_entry(
        firm.id,
        original,
        "Segunda correção",
        member,
        admin.id,
        "2027-04-02",
    ));
    let (one, two) = tokio::join!(first, second);
    assert_eq!(usize::from(one.is_ok()) + usize::from(two.is_ok()), 1);
    assert_eq!(
        query!("SELECT count(*) FROM finance_entries WHERE firm_id = {firm.id} AND reverses_entry_id = {original}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        1
    );
    Ok(())
}

/// Rules 8 and 20: concurrent category nature changes and entries cannot both commit across the lock boundary.
#[laravel::test]
async fn rule_8_category_change_and_entry_race_is_serialized(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta concorrência", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let category_id =
        finance::create_category(firm.id, "race_category", "Categoria corrida", "despesa", admin.id).await?;
    let insert = Box::pin(finance::create_entry(
        firm.id,
        finance::NewEntry {
            account_id,
            category_id,
            amount_cents: 100,
            direction: "saida",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Corrida concorrente",
            contact_id: None,
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    ));
    let change = Box::pin(finance::update_category(
        firm.id,
        category_id,
        "Despesa pessoal",
        true,
        "despesa_pessoal",
        admin.id,
    ));
    let (inserted, changed) = tokio::join!(insert, change);
    assert!(!inserted.is_ok() || !changed.is_ok());
    Ok(())
}
