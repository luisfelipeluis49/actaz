use super::{PATH, account, category_id, member_id, setup};
use app::services::finance;
use laravel::db::{self, query};
use laravel::testing::prelude::*;
use serde_json::json;

/// Rule 22: plain SQL updates and deletes fail, a reversal is append-only, and the original can be reversed once.
#[laravel::test]
async fn rule_22_entries_are_append_only_and_reverse_once(_: Application) -> laravel::Result<()> {
    let (firm, _, autonomous, _, _) = setup().await?;
    let account_id = account(firm.id, "Conta principal", 0).await?;
    let member = member_id(firm.id, autonomous.id).await?;
    let category_id = category_id(firm.id, "honorarios_contratuais").await?;
    let id = finance::create_entry(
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
async fn rule_20_transfer_is_atomic_and_balance_uses_integer_cents(_: Application) -> laravel::Result<()> {
    let (firm, _, autonomous, _, _) = setup().await?;
    let from = account(firm.id, "Origem", 75_000).await?;
    let to = account(firm.id, "Destino", 2_500).await?;
    let member = member_id(firm.id, autonomous.id).await?;
    let amount = 999_999_999_999_i64;
    finance::create_entry(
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
    let (firm, admin, _, _, _) = setup().await?;
    let account_id = account(firm.id, "Conta", 0).await?;
    let personal = category_id(firm.id, "despesa_pessoal").await?;
    let admin_member = member_id(firm.id, admin.id).await?;
    assert!(
        finance::create_entry(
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
    let historical_personal = finance::create_entry(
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
    let (firm, admin, _, _, _) = setup().await?;
    query!("UPDATE firms SET legal_form = 'autonomo_pf', tax_regime = 'carne_leao' WHERE id = {firm.id}")
        .update()
        .await?;
    let account_id = account(firm.id, "Conta", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    for (code, direction) in [("honorarios_contratuais", "entrada"), ("despesa_pessoal", "saida")] {
        finance::create_entry(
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
    finance::create_entry(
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

#[laravel::test]
async fn reserved_client_and_sucumbencia_liabilities_reject_manual_entries(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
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
