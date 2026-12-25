use super::{PATH, account, category_id, member_id, new_entry, setup};
use app::models::User;
use app::services::finance;
use laravel::db::{self, query};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

/// Rule 22: plain SQL updates and deletes fail, a reversal is append-only, and the original can be reversed once.
#[laravel::test]
async fn rule_22_entries_are_append_only_and_reverse_once(_: Application) -> laravel::Result<()> {
    let (firm, _, autonomous, _, _) = setup().await?;
    let account_id = account(firm.id, "Conta principal", 0).await?;
    let member = member_id(firm.id, autonomous.id).await?;
    let category_id = category_id(firm.id, "honorarios_contratuais").await?;
    let entry = finance::NewEntry {
        occurred_on: "2027-04-02",
        ..new_entry(account_id, category_id, 2500, "Honorário", member, autonomous.id)
    };
    let id = finance::create_entry(firm.id, entry).await?;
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
    fund_and_transfer(firm.id, [from, to], [member, autonomous.id], amount).await?;
    assert_eq!(account_balance(firm.id, from).await?, 75_000 + amount - 50_000);
    assert_eq!(transfer_entry_count(firm.id).await?, 2);
    assert_one_sided_transfer_is_rejected(firm.id, from, member).await?;
    assert_eq!(transfer_entry_count(firm.id).await?, 2);
    let original_group = query!(
        "SELECT transfer_group_id::text FROM finance_entries
        WHERE firm_id = {firm.id} AND account_id = {from} AND transfer_group_id IS NOT NULL"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    assert_transfer_audit(firm.id, &original_group).await?;
    assert_transfer_reverses_once(firm.id, &original_group, [from, to], [member, autonomous.id]).await?;
    assert_eq!(account_balance(firm.id, from).await?, 75_000 + amount);
    Ok(())
}

async fn fund_and_transfer(firm_id: i64, accounts: [i64; 2], actor: [i64; 2], amount: i64) -> laravel::Result<()> {
    let [from, to] = accounts;
    let revenue_category = category_id(firm_id, "honorarios_contratuais").await?;
    let revenue = new_entry(from, revenue_category, amount, "Receita de teste", actor[0], actor[1]);
    finance::create_entry(firm_id, revenue).await?;
    finance::transfer(
        firm_id,
        finance::NewTransfer {
            from_account: from,
            to_account: to,
            amount_cents: 50_000,
            occurred_on: "2027-04-02",
            competence_month: "2027-04-01",
            description: "Mover saldo",
            created_by: actor[0],
            audit_user_id: actor[1],
        },
    )
    .await?;
    Ok(())
}

async fn assert_transfer_reverses_once(
    firm_id: i64,
    group: &str,
    accounts: [i64; 2],
    actor: [i64; 2],
) -> laravel::Result<()> {
    let from_entry = transfer_leg(firm_id, group, accounts[0]).await?;
    let to_entry = transfer_leg(firm_id, group, accounts[1]).await?;
    let reversal_id = finance::reverse_entry(
        firm_id,
        from_entry,
        "Estornar transferência",
        actor[0],
        actor[1],
        "2027-04-04",
    )
    .await?;
    assert_reversal_audit(firm_id, reversal_id, from_entry).await?;
    let reversal_count = query!(
        "SELECT count(*) FROM finance_entries WHERE firm_id = {firm_id}
        AND reverses_entry_id IN (SELECT id FROM finance_entries WHERE firm_id = {firm_id} AND transfer_group_id::text = {group})"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    assert_eq!(reversal_count, 2);
    assert!(
        finance::reverse_entry(firm_id, to_entry, "Segundo estorno", actor[0], actor[1], "2027-04-05")
            .await
            .is_err()
    );
    Ok(())
}

async fn account_balance(firm_id: i64, account_id: i64) -> laravel::Result<i64> {
    Ok(query!(
        "SELECT balance_cents::text FROM finance_account_balances WHERE firm_id = {firm_id} AND account_id = {account_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap()
    .parse::<i64>()
    .unwrap())
}

async fn transfer_entry_count(firm_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT count(*) FROM finance_entries WHERE firm_id = {firm_id} AND transfer_group_id IS NOT NULL")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn assert_one_sided_transfer_is_rejected(firm_id: i64, account_id: i64, member: i64) -> laravel::Result<()> {
    let transfer_category = category_id(firm_id, "transferencia_contas").await?;
    let one_sided: laravel::Result<()> = db::transaction(async |tx| {
        db::query!(
            tx,
            "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
            occurred_on, competence_month, description, created_by, transfer_group_id)
            VALUES ({firm_id}, {account_id}, {transfer_category}, 10, 'saida', '2027-04-03', '2027-04-01',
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
    Ok(())
}

async fn assert_transfer_audit(firm_id: i64, group: &str) -> laravel::Result<()> {
    let (subject, metadata) = query!(
        "SELECT subject_key, metadata FROM activity_log WHERE firm_id = {firm_id} AND action = 'finance.transfer.created'"
    )
    .select_one_as::<(Option<String>, serde_json::Value)>()
    .await?
    .unwrap();
    assert_eq!(subject.as_deref(), Some(group));
    assert_eq!(metadata, json!({"kind":"transferencia"}));
    Ok(())
}

async fn transfer_leg(firm_id: i64, group: &str, account_id: i64) -> laravel::Result<i64> {
    Ok(query!(
        "SELECT id FROM finance_entries WHERE firm_id = {firm_id} AND transfer_group_id::text = {group} AND account_id = {account_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

async fn assert_reversal_audit(firm_id: i64, reversal_id: i64, reversed_entry: i64) -> laravel::Result<()> {
    let (subject, metadata) = query!(
        "SELECT subject_id, metadata FROM activity_log WHERE firm_id = {firm_id} AND action = 'finance.entry.reversed'"
    )
    .select_one_as::<(Option<i64>, serde_json::Value)>()
    .await?
    .unwrap();
    assert_eq!(subject, Some(reversal_id));
    assert_eq!(metadata, json!({"reverses_entry_id": reversed_entry}));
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
    let ids = [account_id, personal];
    let entry = finance::NewEntry {
        direction: "saida",
        ..new_entry(account_id, personal, 100, "Pessoal", admin_member, admin.id)
    };
    assert!(finance::create_entry(firm.id, entry).await.is_err());
    let society_message = "Despesas pessoais não podem ser lançadas nos livros da sociedade.";
    assert_personal_http_blocked(&app, &admin, ids, society_message).await;
    assert_personal_insert_rejected(firm.id, ids, admin_member).await;
    query!("UPDATE firms SET legal_form = 'sociedade_unipessoal' WHERE id = {firm.id}")
        .update()
        .await?;
    let solo_message = "adiantamento de distribuição de lucros";
    assert_personal_http_blocked(&app, &admin, ids, solo_message).await;
    assert_personal_insert_rejected(firm.id, ids, admin_member).await;
    assert_pf_may_record_personal_expense(&app, firm.id, &admin, ids, admin_member).await?;
    Ok(())
}

fn personal_expense_body(account_id: i64, category: i64) -> serde_json::Value {
    json!({
        "account_id": account_id, "category_id": category, "amount_brl": "1,00", "direction": "saida",
        "occurred_on": "2027-04-01", "competence_month": "2027-04-01", "description": "Pessoal"
    })
}

async fn assert_personal_http_blocked(app: &Application, admin: &User, ids: [i64; 2], message: &str) {
    let blocked = app
        .post("/erp/financeiro/lancamentos")
        .acting_as(admin)
        .json(personal_expense_body(ids[0], ids[1]))
        .await;
    blocked.assert_status(422);
    assert!(blocked.text().contains(message));
}

async fn assert_personal_insert_rejected(firm_id: i64, ids: [i64; 2], member: i64) {
    let [account_id, personal] = ids;
    assert!(
        query!(
            "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
        occurred_on, competence_month, description, created_by)
        VALUES ({firm_id}, {account_id}, {personal}, 100, 'saida', '2027-04-01', '2027-04-01', 'plain', {member})"
        )
        .insert()
        .await
        .is_err()
    );
}

async fn assert_pf_may_record_personal_expense(
    app: &Application,
    firm_id: i64,
    admin: &User,
    ids: [i64; 2],
    admin_member: i64,
) -> laravel::Result<()> {
    query!("UPDATE firms SET legal_form = 'autonomo_pf', tax_regime = 'carne_leao', revenue_recognition = 'caixa' WHERE id = {firm_id}")
        .update().await?;
    app.get(PATH)
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("personal_expense_warning", true);
    let entry = finance::NewEntry {
        direction: "saida",
        ..new_entry(
            ids[0],
            ids[1],
            100,
            "Despesa pessoal histórica PF",
            admin_member,
            admin.id,
        )
    };
    let historical_personal = finance::create_entry(firm_id, entry).await?;
    assert_reclassified_firm_may_reverse(firm_id, historical_personal, [admin_member, admin.id]).await?;
    Ok(())
}

async fn assert_reclassified_firm_may_reverse(firm_id: i64, entry_id: i64, actor: [i64; 2]) -> laravel::Result<()> {
    query!("UPDATE firms SET legal_form = 'sociedade', tax_regime = 'simples_nacional' WHERE id = {firm_id}")
        .update()
        .await?;
    assert!(
        finance::reverse_entry(
            firm_id,
            entry_id,
            "Estorno de despesa PF histórica",
            actor[0],
            actor[1],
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
    // The movements below have happened: a later one would be forecast.
    app.travel_to("2027-05-03T15:00:00Z".parse::<Timestamp>()?);
    query!("UPDATE firms SET legal_form = 'autonomo_pf', tax_regime = 'carne_leao' WHERE id = {firm.id}")
        .update()
        .await?;
    let account_id = account(firm.id, "Conta", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    for (code, direction) in [("honorarios_contratuais", "entrada"), ("despesa_pessoal", "saida")] {
        let category = category_id(firm.id, code).await?;
        seed_book_entry(firm.id, [account_id, category], direction, [member, admin.id]).await?;
    }
    let passivo_category = category_id(firm.id, "valores_terceiros").await?;
    let passivo_description = laravel::crypt::encrypt_string("Teste")?;
    query!("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by)
        VALUES({firm.id},{account_id},{passivo_category},100,'entrada','2027-04-03','2027-04-01',{passivo_description},{member})")
        .insert().await?;
    let fee_category = category_id(firm.id, "honorarios_contratuais").await?;
    let movement = finance::NewEntry {
        occurred_on: "2027-04-20",
        competence_month: "2027-03-01",
        ..new_entry(
            account_id,
            fee_category,
            200,
            "Receita pelo movimento",
            member,
            admin.id,
        )
    };
    finance::create_entry(firm.id, movement).await?;
    seed_excluded_transfer(firm.id, account_id, [member, admin.id]).await?;
    let rows = finance::book(firm.id, "2027-04", "2027-04").await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].category_code, "honorarios_contratuais");
    assert_eq!(rows[0].total_cents, "300");
    assert_book_csv_excludes_non_revenue(&app, &admin).await;
    Ok(())
}

async fn seed_excluded_transfer(firm_id: i64, account_id: i64, actor: [i64; 2]) -> laravel::Result<()> {
    let destination = account(firm_id, "Destino do Livro", 0).await?;
    finance::transfer(
        firm_id,
        finance::NewTransfer {
            from_account: account_id,
            to_account: destination,
            amount_cents: 100,
            occurred_on: "2027-04-03",
            competence_month: "2027-03-01",
            description: "Transferência excluída",
            created_by: actor[0],
            audit_user_id: actor[1],
        },
    )
    .await?;
    Ok(())
}

async fn seed_book_entry(firm_id: i64, ids: [i64; 2], direction: &str, actor: [i64; 2]) -> laravel::Result<()> {
    let entry = finance::NewEntry {
        direction,
        occurred_on: "2027-04-03",
        ..new_entry(ids[0], ids[1], 100, "Teste", actor[0], actor[1])
    };
    finance::create_entry(firm_id, entry).await?;
    Ok(())
}

async fn assert_book_csv_excludes_non_revenue(app: &Application, admin: &User) {
    let csv = app
        .get("/erp/financeiro/livro-caixa.csv?from=2027-04&until=2027-04")
        .acting_as(admin)
        .await;
    csv.assert_ok().assert_download("livro-caixa.csv");
    let csv_text = csv.text();
    assert!(csv_text.contains("honorarios_contratuais"));
    assert!(csv_text.contains("TOTAL DE ENTRADAS"));
    assert!(!csv_text.contains("despesa_pessoal"));
    assert!(!csv_text.contains("valores_terceiros"));
    assert!(!csv_text.contains("transferencia_contas"));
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
        let category = category_id(firm.id, code).await?;
        let ids = [account_id, category];
        let label = format!("reserved category: {code}");
        assert_manual_exit_rejected(firm.id, ids, "Entrada manual bloqueada", [member, admin.id], &label).await;
    }
    let custom_liability = query!("INSERT INTO finance_categories(firm_id,code,name,nature) VALUES ({firm.id},'custom_client_fund_liability','Passivo personalizado de terceiros','passivo_terceiros') RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let ids = [account_id, custom_liability];
    let label = "custom third-party liability category";
    assert_manual_exit_rejected(
        firm.id,
        ids,
        "Passivo de terceiros bloqueado",
        [member, admin.id],
        label,
    )
    .await;
    Ok(())
}

async fn assert_manual_exit_rejected(firm_id: i64, ids: [i64; 2], description: &str, actor: [i64; 2], label: &str) {
    let entry = finance::NewEntry {
        direction: "saida",
        ..new_entry(ids[0], ids[1], 100, description, actor[0], actor[1])
    };
    let error = finance::create_entry(firm_id, entry).await.unwrap_err();
    assert_eq!(error.status(), 422, "{label}");
}

/// Money out on an income category lowers the revenue and the taxes (#519): only with the answer that it is a refund.
#[laravel::test]
async fn money_out_on_an_income_category_needs_the_answer_that_it_is_a_refund(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let account_id = account(firm.id, "Conta de devolução", 0).await?;
    let fees = category_id(firm.id, "honorarios_contratuais").await?;
    let mut body = json!({
        "account_id": account_id, "category_id": fees, "amount_brl": "1,00", "direction": "saida",
        "occurred_on": "2027-04-01", "competence_month": "2027-04-01", "description": "Devolução de honorários"
    });
    let refused = app
        .post("/erp/financeiro/lancamentos")
        .acting_as(&admin)
        .json(body.clone())
        .await;
    refused.assert_status(422);
    assert!(refused.text().contains("income_refund"));
    let booked = async || {
        query!("SELECT count(*) FROM finance_entries WHERE firm_id = {firm.id} AND account_id = {account_id}")
            .scalar::<i64>()
            .await
    };
    assert_eq!(booked().await?, Some(0));
    body["income_refund"] = json!(true);
    app.post("/erp/financeiro/lancamentos")
        .acting_as(&admin)
        .json(body)
        .await
        .assert_redirect();
    assert_eq!(booked().await?, Some(1));
    Ok(())
}
