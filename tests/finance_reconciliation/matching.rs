use crate::common::finance::category;
use crate::common::members::member;
use app::models::Firm;
use app::services::bank_reconciliation as reconciliation;
use app::services::finance;
use laravel::db::query;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{account, entry, import, one_line_statement, setup};

/// A category chosen without saying that the money goes back to a client.
fn plain(id: i64) -> reconciliation::LineCategory {
    reconciliation::LineCategory {
        id,
        income_refund: false,
    }
}

/// Firm, admin and membership shared by the matching tests.
#[derive(Clone, Copy)]
struct Ids {
    firm_id: i64,
    admin_id: i64,
    member: i64,
}

impl Ids {
    async fn new(firm_id: i64, admin_id: i64) -> laravel::Result<Self> {
        Ok(Self {
            firm_id,
            admin_id,
            member: member(firm_id, admin_id).await?,
        })
    }

    async fn entry(
        &self,
        account_id: i64,
        category_code: &str,
        amount_cents: i64,
        direction: &str,
        date: &str,
        description: &str,
    ) -> laravel::Result<i64> {
        let category_id = category(self.firm_id, category_code).await?;
        entry(
            self.firm_id,
            account_id,
            category_id,
            amount_cents,
            direction,
            date,
            description,
            self.member,
            self.admin_id,
        )
        .await
    }

    async fn first_line(&self, import_id: i64) -> laravel::Result<i64> {
        let firm_id = self.firm_id;
        Ok(query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm_id} AND import_id = {import_id} ORDER BY id LIMIT 1")
            .scalar::<i64>().await?.unwrap())
    }

    async fn first_outflow_line(&self, import_id: i64) -> laravel::Result<i64> {
        let firm_id = self.firm_id;
        Ok(query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm_id} AND import_id = {import_id} AND amount_cents < 0 ORDER BY id LIMIT 1")
            .scalar::<i64>().await?.unwrap())
    }
}

async fn assert_line_status(line_id: i64, expected: &str) -> laravel::Result<()> {
    let status = query!("SELECT status FROM bank_statement_lines WHERE id = {line_id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(status, expected);
    Ok(())
}

async fn match_insert_fails(firm_id: i64, account_id: i64, line_id: i64, entry_id: i64, member: i64) -> bool {
    query!("INSERT INTO bank_reconciliation_matches (firm_id, account_id, line_id, entry_id, matched_by) VALUES ({firm_id}, {account_id}, {line_id}, {entry_id}, {member})")
        .insert().await.is_err()
}

async fn assert_foreign_firm_entry_is_rejected(ids: Ids, line_id: i64) -> laravel::Result<()> {
    let other_firm = Firm::factory().create().await?;
    let foreign_account = account(other_firm.id, "Conta firma alheia", 0).await?;
    let foreign_member = query!("INSERT INTO firm_user (firm_id, user_id, profile_id, active) SELECT {other_firm.id}, {ids.admin_id}, id, true FROM profiles WHERE name = 'Administrator' RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let foreign_entry = entry(
        other_firm.id,
        foreign_account,
        category(other_firm.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-04",
        "Firma diferente",
        foreign_member,
        ids.admin_id,
    )
    .await?;
    assert!(match_insert_fails(other_firm.id, foreign_account, line_id, foreign_entry, foreign_member).await);
    Ok(())
}

async fn assert_same_firm_mismatches_are_rejected(ids: Ids, account_id: i64, line_id: i64) -> laravel::Result<()> {
    let entry_id = ids
        .entry(
            account_id,
            "honorarios_contratuais",
            100,
            "entrada",
            "2027-04-03",
            "Divergente",
        )
        .await?;
    assert!(match_insert_fails(ids.firm_id, account_id, line_id, entry_id, ids.member).await);
    let wrong_direction = ids
        .entry(
            account_id,
            "aluguel",
            123_456,
            "saida",
            "2027-04-04",
            "Direção divergente",
        )
        .await?;
    assert!(match_insert_fails(ids.firm_id, account_id, line_id, wrong_direction, ids.member).await);
    let other_account = account(ids.firm_id, "Conta incompatível", 0).await?;
    let wrong_account_entry = ids
        .entry(
            other_account,
            "honorarios_contratuais",
            123_456,
            "entrada",
            "2027-04-04",
            "Conta divergente",
        )
        .await?;
    assert!(match_insert_fails(ids.firm_id, account_id, line_id, wrong_account_entry, ids.member).await);
    assert!(match_insert_fails(ids.firm_id, other_account, line_id, entry_id, ids.member).await);
    Ok(())
}

#[laravel::test]
async fn direct_match_insert_rejects_a_database_mismatch(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta mismatch", 0).await?;
    let ids = Ids::new(firm.id, admin.id).await?;
    let member = ids.member;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = ids.first_line(imported.import_id).await?;
    assert_same_firm_mismatches_are_rejected(ids, account_id, line_id).await?;
    assert_foreign_firm_entry_is_rejected(ids, line_id).await?;
    assert_line_status(line_id, "pendente").await?;
    Ok(())
}

async fn assert_custom_liability_category_is_rejected(ids: Ids, restricted_line: i64) -> laravel::Result<()> {
    let custom_liability = query!("INSERT INTO finance_categories(firm_id,code,name,nature) VALUES ({ids.firm_id},'custom_reconciliation_client_fund_liability','Passivo personalizado de terceiros','passivo_terceiros') RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let error = reconciliation::create_from_line(
        ids.firm_id,
        restricted_line,
        plain(custom_liability),
        ids.member,
        ids.admin_id,
    )
    .await
    .unwrap_err();
    assert_eq!(error.status(), 422, "custom third-party liability category");
    assert_line_status(restricted_line, "pendente").await?;
    Ok(())
}

async fn assert_reserved_categories_are_rejected(ids: Ids, restricted_line: i64) -> laravel::Result<()> {
    for code in [
        "valores_terceiros",
        "honorarios_sucumbencia",
        "sucumbencia_pendente_rateio",
        "sucumbencia_devida_advogado",
    ] {
        let error = reconciliation::create_from_line(
            ids.firm_id,
            restricted_line,
            plain(category(ids.firm_id, code).await?),
            ids.member,
            ids.admin_id,
        )
        .await
        .unwrap_err();
        assert_eq!(error.status(), 422, "reserved category: {code}");
    }
    Ok(())
}

async fn assert_restricted_categories_are_rejected(ids: Ids, account_id: i64) -> laravel::Result<()> {
    let restricted = reconciliation::import_statement(
        ids.firm_id,
        account_id,
        one_line_statement("personal-block", -300),
        ids.member,
        ids.admin_id,
    )
    .await?;
    let restricted_line = ids.first_outflow_line(restricted.import_id).await?;
    assert!(
        reconciliation::create_from_line(
            ids.firm_id,
            restricted_line,
            plain(category(ids.firm_id, "despesa_pessoal").await?),
            ids.member,
            ids.admin_id
        )
        .await
        .is_err()
    );
    assert_reserved_categories_are_rejected(ids, restricted_line).await?;
    assert_custom_liability_category_is_rejected(ids, restricted_line).await?;
    Ok(())
}

#[laravel::test]
async fn entry_creation_reuses_finance_rules_and_matches_atomically(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta de lançamento", 0).await?;
    let ids = Ids::new(firm.id, admin.id).await?;
    let member = ids.member;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = ids.first_outflow_line(imported.import_id).await?;
    let entry_id = reconciliation::create_from_line(
        firm.id,
        line_id,
        plain(category(firm.id, "aluguel").await?),
        member,
        admin.id,
    )
    .await?;
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id = {firm.id} AND action = 'bank_reconciliation.created_entry' ORDER BY id DESC LIMIT 1").scalar::<serde_json::Value>().await?.unwrap(), json!({"kind":"entry_created", "entry_id":entry_id}));
    let created = reconciliation::reconciliation_entry(firm.id, entry_id).await?.unwrap();
    assert_eq!(created.account_id, account_id);
    assert_eq!(created.amount_cents, "2590");
    assert_eq!(created.direction, "saida");
    assert_eq!(created.occurred_on, "2027-04-04");
    assert_line_status(line_id, "conciliado").await?;

    assert_restricted_categories_are_rejected(ids, account_id).await?;
    Ok(())
}

async fn assert_ignore_and_unignore(ids: Ids, line_id: i64) -> laravel::Result<()> {
    reconciliation::ignore_line(ids.firm_id, line_id, "Duplicidade confirmada", true, ids.admin_id).await?;
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id = {ids.firm_id} AND action = 'bank_reconciliation.ignored' ORDER BY id DESC LIMIT 1").scalar::<serde_json::Value>().await?.unwrap(), json!({"kind":"ignorado"}));
    assert_line_status(line_id, "ignorado").await?;
    reconciliation::ignore_line(ids.firm_id, line_id, "", false, ids.admin_id).await?;
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id = {ids.firm_id} AND action = 'bank_reconciliation.unignored' ORDER BY id DESC LIMIT 1").scalar::<serde_json::Value>().await?.unwrap(), json!({"kind":"pendente"}));
    assert_line_status(line_id, "pendente").await?;
    Ok(())
}

async fn assert_confirmed_match_blocks_reversal(ids: Ids, account_id: i64, line_id: i64) -> laravel::Result<i64> {
    let posted = ids
        .entry(
            account_id,
            "honorarios_contratuais",
            123_456,
            "entrada",
            "2027-04-03",
            "Conciliado",
        )
        .await?;
    reconciliation::confirm_match(ids.firm_id, line_id, posted, ids.member, ids.admin_id).await?;
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id = {ids.firm_id} AND action = 'bank_reconciliation.matched' ORDER BY id DESC LIMIT 1").scalar::<serde_json::Value>().await?.unwrap(), json!({"kind":"match", "entry_id":posted}));
    assert!(
        finance::reverse_entry(ids.firm_id, posted, "Corrigir", ids.member, ids.admin_id, "2027-04-05")
            .await
            .is_err()
    );
    let reversal_reason = laravel::crypt::encrypt_string("SQL direto")?;
    assert!(query!("INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on, competence_month, description, created_by, reverses_entry_id, reversal_reason_encrypted) SELECT {ids.firm_id}, account_id, category_id, amount_cents, 'saida', '2027-04-05', '2027-04-01', 'plain', {ids.member}, id, {reversal_reason} FROM finance_entries WHERE firm_id = {ids.firm_id} AND id = {posted}")
        .insert().await.is_err());
    Ok(posted)
}

async fn assert_unmatch_keeps_history(ids: Ids, line_id: i64, posted: i64) -> laravel::Result<()> {
    reconciliation::unmatch(ids.firm_id, line_id, ids.member, ids.admin_id).await?;
    let first_match_id =
        query!("SELECT id FROM bank_reconciliation_matches WHERE firm_id = {ids.firm_id} AND line_id = {line_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id = {ids.firm_id} AND action = 'bank_reconciliation.unmatched' ORDER BY id DESC LIMIT 1").scalar::<serde_json::Value>().await?.unwrap(), json!({"kind":"unmatch", "entry_id":posted, "match_id":first_match_id}));
    assert_eq!(query!("SELECT count(*) FROM bank_reconciliation_matches WHERE firm_id = {ids.firm_id} AND line_id = {line_id} AND unmatched_at IS NOT NULL").scalar::<i64>().await?.unwrap(), 1);
    assert_line_status(line_id, "pendente").await?;
    assert!(
        query!("DELETE FROM bank_reconciliation_matches WHERE firm_id = {ids.firm_id} AND id = {first_match_id}")
            .delete()
            .await
            .is_err()
    );
    assert!(query!("UPDATE bank_reconciliation_matches SET matched_by = {ids.member} WHERE firm_id = {ids.firm_id} AND id = {first_match_id}").update().await.is_err());
    Ok(())
}

#[laravel::test]
async fn ignore_unignore_unmatch_history_and_reversal_guard_work(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta de histórico", 0).await?;
    let ids = Ids::new(firm.id, admin.id).await?;
    let member = ids.member;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = ids.first_line(imported.import_id).await?;
    assert_ignore_and_unignore(ids, line_id).await?;

    let posted = assert_confirmed_match_blocks_reversal(ids, account_id, line_id).await?;
    assert_unmatch_keeps_history(ids, line_id, posted).await?;
    let rematch_entry = ids
        .entry(
            account_id,
            "honorarios_contratuais",
            123_456,
            "entrada",
            "2027-04-04",
            "Rematch",
        )
        .await?;
    reconciliation::confirm_match(firm.id, line_id, rematch_entry, member, admin.id).await?;
    assert_eq!(
        query!("SELECT count(*) FROM bank_reconciliation_matches WHERE firm_id = {firm.id} AND line_id = {line_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        2
    );
    assert_eq!(query!("SELECT count(*) FROM bank_reconciliation_matches WHERE firm_id = {firm.id} AND line_id = {line_id} AND unmatched_at IS NULL").scalar::<i64>().await?.unwrap(), 1);
    reconciliation::unmatch(firm.id, line_id, member, admin.id).await?;
    assert!(
        finance::reverse_entry(firm.id, posted, "Após desfazer", member, admin.id, "2027-04-05")
            .await
            .is_ok()
    );
    Ok(())
}

/// Money out on an income category lowers the revenue and the taxes (#519): only with the answer that it is a refund.
#[laravel::test]
async fn an_outflow_on_an_income_category_needs_the_answer_that_it_is_a_refund(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta de devolução", 0).await?;
    let ids = Ids::new(firm.id, admin.id).await?;
    let imported = import(firm.id, account_id, ids.member, admin.id).await?;
    let line_id = ids.first_outflow_line(imported.import_id).await?;
    let path = format!("/erp/financeiro/conciliacao/linhas/{line_id}/lancamento");
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let refused = app
        .post(&path)
        .acting_as(&admin)
        .json(json!({ "category_id": fees }))
        .await;
    refused.assert_status(422);
    assert!(refused.text().contains("income_refund"));
    assert_line_status(line_id, "pendente").await?;
    app.post(&path)
        .acting_as(&admin)
        .json(json!({ "category_id": fees, "income_refund": true }))
        .await
        .assert_redirect();
    assert_line_status(line_id, "conciliado").await
}
