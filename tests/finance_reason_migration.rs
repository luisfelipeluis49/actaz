use app::models::{Contact, Firm, LegalCase, User};
use app::services::{client_funds, finance, invoicing};
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, AssertSqlSafe, query};
use laravel::model::create;
use laravel::testing::prelude::*;

#[path = "../database/migrations/2026_12_05_000482_encrypt_finance_reasons_and_references.rs"]
mod migration;

async fn category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code={code}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

struct Legacy {
    firm_id: i64,
    admin_id: i64,
    membership_id: i64,
    client_id: i64,
    case_id: i64,
    bank: i64,
    holding: i64,
    inactive_account: i64,
    revenue: i64,
    expense: i64,
    canceled_title: i64,
    unsettled_title: i64,
    reversal_id: i64,
    invoice_id: i64,
    authorization_id: i64,
    statement_id: i64,
}

async fn seed_account(firm_id: i64, admin_id: i64, kind: &str, name: &str) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind,
            name,
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2026-01-01",
            audit_user_id: admin_id,
        },
    )
    .await
}

async fn seed_title(f: &Legacy, description: &str, amount_cents: i64) -> laravel::Result<i64> {
    let ids = finance::create_titles(
        f.firm_id,
        finance::NewTitle {
            kind: "receber",
            category_id: f.revenue,
            default_account_id: None,
            contact_id: Some(f.client_id),
            legal_case_id: Some(f.case_id),
            description,
            document_number: None,
            issued_on: "2026-01-01",
            due_on: "2026-02-01",
            competence_month: "2026-01-01",
            amount_cents,
            installments: 1,
            created_by: f.membership_id,
            audit_user_id: f.admin_id,
        },
    )
    .await?;
    Ok(ids[0])
}

async fn membership_of(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn seed_accounts(firm_id: i64, admin_id: i64) -> laravel::Result<(i64, i64, i64)> {
    let bank = seed_account(firm_id, admin_id, "banco", "Conta de migração").await?;
    let holding = seed_account(firm_id, admin_id, "transitoria_terceiros", "Custódia de migração").await?;
    let inactive_account = seed_account(firm_id, admin_id, "banco", "Conta inativa de migração").await?;
    query!("UPDATE finance_accounts SET active=false WHERE firm_id={firm_id} AND id={inactive_account}")
        .update()
        .await?;
    Ok((bank, holding, inactive_account))
}

/// Firm, admin, client and case shared by every legacy row; the money ids are filled in later.
async fn seed_base() -> laravel::Result<Legacy> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let membership_id = membership_of(firm.id, admin.id).await?;
    let client = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "client",
        status: "active",
        name: "Cliente da migração",
    })
    .await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(client.id) }).await?;
    let (bank, holding, inactive_account) = seed_accounts(firm.id, admin.id).await?;
    Ok(Legacy {
        firm_id: firm.id,
        admin_id: admin.id,
        membership_id,
        client_id: client.id,
        case_id: legal_case.id,
        bank,
        holding,
        inactive_account,
        revenue: category(firm.id, "honorarios_contratuais").await?,
        expense: category(firm.id, "custas_adiantadas").await?,
        canceled_title: 0,
        unsettled_title: 0,
        reversal_id: 0,
        invoice_id: 0,
        authorization_id: 0,
        statement_id: 0,
    })
}

async fn seed_titles(f: &mut Legacy) -> laravel::Result<()> {
    f.canceled_title = seed_title(f, "Título legado cancelado", 1_000).await?;
    finance::cancel_title(f.firm_id, f.canceled_title, "Motivo legado do título", f.admin_id).await?;
    f.unsettled_title = seed_title(f, "Título aberto para validar a guarda", 2_000).await?;
    Ok(())
}

async fn seed_reversal(f: &mut Legacy) -> laravel::Result<()> {
    let original_entry = finance::create_entry(
        f.firm_id,
        finance::NewEntry {
            account_id: f.bank,
            category_id: f.revenue,
            amount_cents: 1_000,
            direction: "entrada",
            occurred_on: "2026-01-01",
            competence_month: "2026-01-01",
            description: "Receita para estorno legado",
            contact_id: Some(f.client_id),
            legal_case_id: Some(f.case_id),
            created_by: f.membership_id,
            audit_user_id: f.admin_id,
        },
    )
    .await?;
    f.reversal_id = finance::reverse_entry(
        f.firm_id,
        original_entry,
        "Motivo legado do estorno",
        f.membership_id,
        f.admin_id,
        "2026-01-02",
    )
    .await?;
    Ok(())
}

async fn seed_invoice(f: &mut Legacy) -> laravel::Result<()> {
    let encrypted_description = crypt::encrypt_string("Atividade de fatura da migração")?;
    let (firm_id, membership_id, case_id) = (f.firm_id, f.membership_id, f.case_id);
    let time_entry_id = query!("INSERT INTO time_entries(firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
        VALUES({firm_id},{membership_id},{case_id},'2026-01-01',60,{encrypted_description},true,'aprovado',1_000,'associado_pleno') RETURNING id")
        .scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))?;
    f.invoice_id = invoicing::create_draft(
        f.firm_id,
        f.client_id,
        &[time_entry_id],
        "2026-01-01",
        false,
        None,
        None,
        f.admin_id,
    )
    .await?;
    invoicing::emit(
        f.firm_id,
        f.invoice_id,
        f.revenue,
        "2026-02-01",
        "2026-01-02",
        f.admin_id,
    )
    .await?;
    invoicing::cancel(f.firm_id, f.invoice_id, "Motivo legado da fatura", f.admin_id).await?;
    Ok(())
}

async fn seed_client_funds(f: &mut Legacy) -> laravel::Result<()> {
    f.authorization_id = client_funds::create_fee_authorization(
        f.firm_id,
        f.client_id,
        Some(f.case_id),
        "clausula_contratual",
        "Referência legada de autorização",
        Some("Cláusula de retenção legada."),
        None,
        f.membership_id,
        f.admin_id,
    )
    .await?;
    Ok(())
}

async fn seed_statement(f: &mut Legacy) -> laravel::Result<()> {
    let receipt_id = client_funds::create_receipt(
        f.firm_id,
        client_funds::NewReceipt {
            contact_id: f.client_id,
            legal_case_id: Some(f.case_id),
            origin: "levantamento",
            gross_cents: 1_000,
            cleared_on: "2026-01-03",
            description: "Recibo para prestação legada",
            account_id: f.holding,
            created_by: f.membership_id,
            audit_user_id: f.admin_id,
        },
    )
    .await?;
    f.statement_id = client_funds::create_statement(
        f.firm_id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            fee_for: None,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: f.holding,
            firm_account_id: f.bank,
            destination_account_id: f.bank,
            transferred_on: "2026-01-04",
            proof_reference: "Referência legada do comprovante",
            created_by: f.membership_id,
            audit_user_id: f.admin_id,
        },
    )
    .await?;
    Ok(())
}

/// Rewrites the encrypted reason columns back to the legacy plaintext shape.
async fn downgrade_to_legacy_schema(tx: &mut db::Transaction<'_>) -> laravel::Result<()> {
    tx.query("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    for sql in [
        "ALTER TABLE finance_titles DISABLE TRIGGER USER",
        "ALTER TABLE finance_entries DISABLE TRIGGER USER",
        "ALTER TABLE invoices DISABLE TRIGGER USER",
        "ALTER TABLE fee_retention_authorizations DISABLE TRIGGER USER",
        "ALTER TABLE client_fund_statements DISABLE TRIGGER USER",
        "ALTER TABLE finance_titles DROP CONSTRAINT finance_titles_cancellation_reason_encrypted_check, DROP COLUMN cancellation_reason_encrypted, ADD COLUMN cancellation_reason VARCHAR(160)",
        "ALTER TABLE finance_entries DROP CONSTRAINT finance_entries_reversal_reason_encrypted_check, DROP COLUMN reversal_reason_encrypted, ADD COLUMN reversal_reason VARCHAR(160)",
        "ALTER TABLE invoices DROP CONSTRAINT invoices_cancellation_reason_encrypted_check, DROP COLUMN cancellation_reason_encrypted, ADD COLUMN cancellation_reason VARCHAR(160)",
        "ALTER TABLE fee_retention_authorizations DROP COLUMN document_reference_encrypted, ADD COLUMN document_reference VARCHAR(160) NOT NULL DEFAULT 'legacy fixture'",
        "ALTER TABLE client_fund_statements DROP COLUMN proof_reference_encrypted, ADD COLUMN proof_reference TEXT NOT NULL DEFAULT 'legacy fixture'",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

async fn restore_legacy_values_and_checks(tx: &mut db::Transaction<'_>, f: &Legacy) -> laravel::Result<()> {
    let (firm, reversal_id, invoice_id) = (f.firm_id, f.reversal_id, f.invoice_id);
    let (authorization_id, statement_id) = (f.authorization_id, f.statement_id);
    tx.query("UPDATE finance_titles SET cancellation_reason='Motivo legado do título' WHERE firm_id=$1 AND status='cancelado'")
        .bind(firm).update().await?;
    tx.query("UPDATE finance_entries SET reversal_reason='Motivo legado do estorno' WHERE firm_id=$1 AND id=$2")
        .bind(firm)
        .bind(reversal_id)
        .update()
        .await?;
    tx.query("UPDATE invoices SET cancellation_reason='Motivo legado da fatura' WHERE firm_id=$1 AND id=$2")
        .bind(firm)
        .bind(invoice_id)
        .update()
        .await?;
    tx.query("UPDATE fee_retention_authorizations SET document_reference='Referência legada de autorização' WHERE firm_id=$1 AND id=$2")
        .bind(firm).bind(authorization_id).update().await?;
    tx.query("UPDATE client_fund_statements SET proof_reference='Referência legada do comprovante' WHERE firm_id=$1 AND id=$2")
        .bind(firm).bind(statement_id).update().await?;
    for sql in [
        "ALTER TABLE finance_titles ADD CONSTRAINT legacy_title_reason_check CHECK ((status='cancelado')=(cancellation_reason IS NOT NULL))",
        "ALTER TABLE finance_entries ADD CONSTRAINT legacy_entry_reason_check CHECK ((reverses_entry_id IS NULL)=(reversal_reason IS NULL))",
        "ALTER TABLE invoices ADD CONSTRAINT legacy_invoice_reason_check CHECK ((status='cancelada')=(cancellation_reason IS NOT NULL))",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

async fn assert_legacy_columns_dropped(tx: &mut db::Transaction<'_>) -> laravel::Result<()> {
    for (table, column) in [
        ("finance_titles", "cancellation_reason"),
        ("finance_entries", "reversal_reason"),
        ("invoices", "cancellation_reason"),
        ("fee_retention_authorizations", "document_reference"),
        ("client_fund_statements", "proof_reference"),
    ] {
        let count = tx.query("SELECT count(*) FROM information_schema.columns WHERE table_schema=current_schema() AND table_name=$1 AND column_name=$2")
            .bind(table).bind(column).scalar::<i64>().await?.unwrap_or(0);
        assert_eq!(count, 0, "legacy plaintext column remains: {table}.{column}");
    }
    Ok(())
}

async fn encrypted_reason(
    tx: &mut db::Transaction<'_>,
    sql: &'static str,
    firm_id: i64,
    id: i64,
) -> laravel::Result<Encrypted<String>> {
    tx.query(sql)
        .bind(firm_id)
        .bind(id)
        .scalar::<Encrypted<String>>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn assert_reasons_were_encrypted(tx: &mut db::Transaction<'_>, f: &Legacy) -> laravel::Result<()> {
    let firm_id = f.firm_id;
    let title_reason = encrypted_reason(
        tx,
        "SELECT cancellation_reason_encrypted FROM finance_titles WHERE firm_id=$1 AND id=$2",
        firm_id,
        f.canceled_title,
    )
    .await?;
    let entry_reason = encrypted_reason(
        tx,
        "SELECT reversal_reason_encrypted FROM finance_entries WHERE firm_id=$1 AND id=$2",
        firm_id,
        f.reversal_id,
    )
    .await?;
    let invoice_reason = encrypted_reason(
        tx,
        "SELECT cancellation_reason_encrypted FROM invoices WHERE firm_id=$1 AND id=$2",
        firm_id,
        f.invoice_id,
    )
    .await?;
    assert_eq!(title_reason.as_str(), "Motivo legado do título");
    assert_eq!(entry_reason.as_str(), "Motivo legado do estorno");
    assert_eq!(invoice_reason.as_str(), "Motivo legado da fatura");
    Ok(())
}

async fn assert_references_were_encrypted(tx: &mut db::Transaction<'_>, f: &Legacy) -> laravel::Result<()> {
    let firm_id = f.firm_id;
    let authorization_reference = encrypted_reason(
        tx,
        "SELECT document_reference_encrypted FROM fee_retention_authorizations WHERE firm_id=$1 AND id=$2",
        firm_id,
        f.authorization_id,
    )
    .await?;
    let proof_reference = encrypted_reason(
        tx,
        "SELECT proof_reference_encrypted FROM client_fund_statements WHERE firm_id=$1 AND id=$2",
        firm_id,
        f.statement_id,
    )
    .await?;
    assert_eq!(authorization_reference.as_str(), "Referência legada de autorização");
    assert_eq!(proof_reference.as_str(), "Referência legada do comprovante");
    Ok(())
}

async fn assert_title_guards_are_restored(tx: &mut db::Transaction<'_>, f: &Legacy) -> laravel::Result<()> {
    let (firm_id, revenue, expense, membership_id) = (f.firm_id, f.revenue, f.expense, f.membership_id);
    let (inactive_account, unsettled_title) = (f.inactive_account, f.unsettled_title);
    let inactive_default_guard = format!("DO $guard$ DECLARE rejected BOOLEAN := FALSE; BEGIN
            BEGIN
                INSERT INTO finance_titles(firm_id,kind,category_id,default_account_id,description,issued_on,due_on,competence_month,amount_cents,created_by)
                VALUES ({},'receber',{},{},'Título inválido de teste','2026-01-01','2026-02-01','2026-01-01',100,{});
            EXCEPTION WHEN OTHERS THEN
                IF SQLERRM='default account must be active' THEN rejected:=TRUE; ELSE RAISE; END IF;
            END;
            IF NOT rejected THEN RAISE EXCEPTION 'inactive default account guard did not reject'; END IF;
        END $guard$;", firm_id, revenue, inactive_account, membership_id);
    tx.query(AssertSqlSafe(inactive_default_guard)).statement().await?;

    let incompatible_category_guard = format!("DO $guard$ DECLARE rejected BOOLEAN := FALSE; BEGIN
            BEGIN
                UPDATE finance_titles SET category_id={} WHERE firm_id={} AND id={};
            EXCEPTION WHEN OTHERS THEN
                IF SQLERRM='finance title requires an active compatible category' THEN rejected:=TRUE; ELSE RAISE; END IF;
            END;
            IF NOT rejected THEN RAISE EXCEPTION 'incompatible category guard did not reject'; END IF;
        END $guard$;", expense, firm_id, unsettled_title);
    tx.query(AssertSqlSafe(incompatible_category_guard)).statement().await?;
    Ok(())
}

async fn migrate_and_check(tx: &mut db::Transaction<'_>, f: &Legacy) -> laravel::Result<()> {
    downgrade_to_legacy_schema(tx).await?;
    restore_legacy_values_and_checks(tx, f).await?;
    migration::migrate(tx).await?;
    assert_legacy_columns_dropped(tx).await?;
    assert_reasons_were_encrypted(tx, f).await?;
    assert_references_were_encrypted(tx, f).await?;
    assert_title_guards_are_restored(tx, f).await?;
    Err(laravel::abort(409))
}

#[laravel::test]
async fn populated_legacy_finance_rows_upgrade_and_restore_title_guards(_: Application) -> laravel::Result<()> {
    let mut legacy = seed_base().await?;
    seed_titles(&mut legacy).await?;
    seed_reversal(&mut legacy).await?;
    seed_invoice(&mut legacy).await?;
    seed_client_funds(&mut legacy).await?;
    seed_statement(&mut legacy).await?;

    let migration: laravel::Result<()> = db::transaction(async |tx| migrate_and_check(tx, &legacy).await).await;
    match migration {
        Err(error) if error.status() == 409 => {}
        Err(error) => panic!("migration test failed before intentional rollback: {error:?}"),
        Ok(()) => panic!("migration test transaction unexpectedly committed"),
    }
    Ok(())
}
