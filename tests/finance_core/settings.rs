use super::{PATH, account, category_id, member_id, new_entry, setup, setup_on};
use app::http::handlers::erp::finance::csv_text_cell;
use app::models::Firm;
use app::services::finance;
use laravel::db::query;
use laravel::testing::prelude::*;
use serde_json::json;

/// Rule 21: the tax defaults are applied, Carnê-Leão pairs only with PF, and PF cash recognition cannot be changed.
#[laravel::test]
async fn rule_21_fiscal_checks_and_defaults(_: Application) -> laravel::Result<()> {
    let firm = Firm::factory().create().await?;
    query!("UPDATE firms SET tax_regime = 'simples_nacional' WHERE id = {firm.id}")
        .update()
        .await?;
    assert_eq!(revenue_recognition(firm.id).await?, "caixa");
    query!("UPDATE firms SET tax_regime = 'lucro_presumido' WHERE id = {firm.id}")
        .update()
        .await?;
    assert_eq!(revenue_recognition(firm.id).await?, "caixa");
    query!("UPDATE firms SET tax_regime = 'lucro_real' WHERE id = {firm.id}")
        .update()
        .await?;
    assert_eq!(revenue_recognition(firm.id).await?, "competencia");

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

    assert_pf_fiscal_profile_is_locked(firm.id).await?;
    Ok(())
}

async fn assert_pf_fiscal_profile_is_locked(firm_id: i64) -> laravel::Result<()> {
    query!("UPDATE firms SET legal_form = 'autonomo_pf', tax_regime = 'carne_leao' WHERE id = {firm_id}")
        .update()
        .await?;
    assert_eq!(revenue_recognition(firm_id).await?, "caixa");
    assert!(
        query!("UPDATE firms SET revenue_recognition = 'competencia' WHERE id = {firm_id}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("UPDATE firms SET tax_regime = 'simples_nacional' WHERE id = {firm_id}")
            .update()
            .await
            .is_err()
    );
    Ok(())
}

async fn revenue_recognition(firm_id: i64) -> laravel::Result<String> {
    Ok(query!("SELECT revenue_recognition FROM firms WHERE id = {firm_id}")
        .scalar::<String>()
        .await?
        .unwrap())
}

/// Rule 22 audit: activity metadata contains the entry kind and ids only, never cents or description text.
#[laravel::test]
async fn rule_22_activity_metadata_excludes_money_and_descriptions(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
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
async fn rule_22_finance_settings_roll_back_when_audit_fails(_: Application) -> laravel::Result<()> {
    let (firm, _admin, _, _, _) = setup().await?;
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

    assert_category_writes_roll_back(firm.id, invalid_actor).await?;
    assert_profile_and_account_writes_roll_back(firm.id, invalid_actor).await?;
    Ok(())
}

async fn assert_category_writes_roll_back(firm_id: i64, invalid_actor: i64) -> laravel::Result<()> {
    assert!(
        finance::create_category(
            firm_id,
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
            "SELECT EXISTS (SELECT 1 FROM finance_categories WHERE firm_id = {firm_id} AND code = 'rollback_category')"
        )
        .scalar::<bool>()
        .await?
        .unwrap()
    );

    assert_category_update_rolls_back(firm_id, invalid_actor).await?;
    Ok(())
}

async fn assert_category_update_rolls_back(firm_id: i64, invalid_actor: i64) -> laravel::Result<()> {
    let category = category_id(firm_id, "honorarios_contratuais").await?;
    assert!(
        finance::update_category(
            firm_id,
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
        query!("SELECT name FROM finance_categories WHERE firm_id = {firm_id} AND id = {category}")
            .scalar::<String>()
            .await?
            .unwrap(),
        "Honorários contratuais"
    );
    Ok(())
}

async fn assert_profile_and_account_writes_roll_back(firm_id: i64, invalid_actor: i64) -> laravel::Result<()> {
    assert!(
        finance::update_fiscal_profile(
            firm_id,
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
        query!("SELECT legal_form FROM firms WHERE id = {firm_id}")
            .scalar::<String>()
            .await?
            .unwrap(),
        "sociedade"
    );

    let account_id = account(firm_id, "Conta com auditoria", 0).await?;
    assert!(
        finance::deactivate_account(firm_id, account_id, invalid_actor)
            .await
            .is_err()
    );
    assert!(
        query!("SELECT active FROM finance_accounts WHERE firm_id = {firm_id} AND id = {account_id}")
            .scalar::<bool>()
            .await?
            .unwrap()
    );
    Ok(())
}

/// Rule 20 model: each newly created firm receives its own stable set of finance categories.
#[laravel::test]
async fn rule_20_new_firms_seed_categories_by_firm(_: Application) -> laravel::Result<()> {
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
    let (firm, admin, _, _, _) = setup().await?;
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

    let (firm, admin, _, _, _) = setup().await?;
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
    let (firm, admin, _, _, _) = setup_on(&app, "2027-05-01").await?;
    let account_id = account(firm.id, "Conta CSV", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let category_id = finance::create_category(firm.id, "formula", "=2+2", "receita", admin.id).await?;
    let entry = new_entry(account_id, category_id, 100, "CSV", member, admin.id);
    finance::create_entry(firm.id, entry).await?;
    let csv = app
        .get("/erp/financeiro/livro-caixa.csv?from=2027-04&until=2027-04")
        .acting_as(&admin)
        .await;
    assert!(csv.text().contains("\"'=2+2\""));
    Ok(())
}
