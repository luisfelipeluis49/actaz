use app::models::{Firm, User};
use app::seeders;
use app::services::finance;
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::testing::prelude::*;
use serde_json::json;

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

async fn account(firm_id: i64, label: &str, opening: i64) -> laravel::Result<i64> {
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
    app.get(PATH)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("accounts.0.account_number_last4", "9012");
    let raw =
        query!("SELECT account_number_encrypted FROM finance_accounts WHERE firm_id = {firm.id} AND id = {account_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    assert!(!raw.contains(number));
    app.command("sealed:rotate-keys").await.assert_successful();
    let rotated =
        query!("SELECT account_number_encrypted FROM finance_accounts WHERE firm_id = {firm.id} AND id = {account_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert!(!rotated.uses_previous_key());
    assert_eq!(rotated.as_str(), number);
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
    let reversal_id = finance::reverse_entry(firm.id, id, "Lançamento incorreto", member, "2027-04-03").await?;
    let direction = query!("SELECT direction FROM finance_entries WHERE firm_id = {firm.id} AND id = {reversal_id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(direction, "saida");
    assert!(
        finance::reverse_entry(firm.id, id, "Segundo estorno", member, "2027-04-04")
            .await
            .is_err()
    );
    Ok(())
}

/// Rules 20 and 22: a transfer is paired in one transaction, and account balances use integer cents.
#[laravel::test]
async fn rule_20_transfer_is_atomic_and_balance_uses_integer_cents(app: Application) -> laravel::Result<()> {
    let (firm, _, autonomous, _, _) = setup(&app).await?;
    let from = account(firm.id, "Origem", 0).await?;
    let to = account(firm.id, "Destino", 0).await?;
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
        },
    )
    .await?;
    let balance =
        query!("SELECT balance_cents FROM finance_account_balances WHERE firm_id = {firm.id} AND account_id = {from}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(balance, amount - 50_000);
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
    finance::reverse_entry(firm.id, from_entry, "Estornar transferência", member, "2027-04-04").await?;
    let reversal_count = query!(
        "SELECT count(*) FROM finance_entries WHERE firm_id = {firm.id}
        AND reverses_entry_id IN (SELECT id FROM finance_entries WHERE firm_id = {firm.id} AND transfer_group_id::text = {original_group})"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    assert_eq!(reversal_count, 2);
    assert!(
        finance::reverse_entry(firm.id, to_entry, "Segundo estorno", member, "2027-04-05")
            .await
            .is_err()
    );
    let restored_balance =
        query!("SELECT balance_cents FROM finance_account_balances WHERE firm_id = {firm.id} AND account_id = {from}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(restored_balance, amount);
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
            },
        )
        .await
        .is_err()
    );
    app.post("/erp/financeiro/lancamentos")
        .acting_as(&admin)
        .json(json!({
            "account_id": account_id, "category_id": personal, "amount_cents": 100, "direction": "saida",
            "occurred_on": "2027-04-01", "competence_month": "2027-04-01", "description": "Pessoal"
        }))
        .await
        .assert_status(422);
    query!("UPDATE firms SET legal_form = 'autonomo_pf', tax_regime = 'carne_leao', revenue_recognition = 'caixa' WHERE id = {firm.id}")
        .update().await?;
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
                description: "Despesa pessoal",
                contact_id: None,
                legal_case_id: None,
                created_by: admin_member,
            },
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
    for (code, direction) in [
        ("honorarios_contratuais", "entrada"),
        ("despesa_pessoal", "saida"),
        ("valores_terceiros", "entrada"),
        ("transferencia_contas", "saida"),
    ] {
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
            },
        )
        .await?;
    }
    let rows = finance::book(firm.id, "2027-04", "2027-04").await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].category_code, "honorarios_contratuais");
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
        app.get("/erp/financeiro/livro-caixa.csv?from=2027-04&until=2027-04")
            .acting_as(user)
            .await
            .assert_status(403);
    }
    let other = Firm::factory().create().await?;
    let other_account = account(other.id, "Outra firma", 0).await?;
    let other_category = category_id(other.id, "aluguel").await?;
    let fee_category = category_id(other.id, "honorarios_contratuais").await?;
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
            "account_id": other_account, "category_id": fee_category, "amount_cents": -1,
            "direction": "invalid", "occurred_on": "bad", "competence_month": "bad", "description": ""
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/transferencias"))
        .acting_as(&admin)
        .json(json!({
            "from_account_id": other_account, "to_account_id": 1, "amount_cents": -1,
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
            "account_id": account_id, "category_id": category_id, "amount_cents": 987654321,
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
    assert_eq!(count, 15);
    assert_eq!(other_count, 15);
    Ok(())
}
