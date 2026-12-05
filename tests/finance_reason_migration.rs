use app::models::{Contact, Firm, LegalCase, User};
use app::seeders;
use app::services::{client_funds, finance, invoicing};
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, query, sqlx::AssertSqlSafe};
use laravel::model::create;
use laravel::testing::prelude::*;

#[path = "../database/migrations/2026_12_05_000482_encrypt_finance_reasons_and_references.rs"]
mod finance_reason_migration;

async fn category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code={code}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

#[laravel::test]
async fn populated_legacy_finance_rows_upgrade_and_restore_title_guards(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let membership_id = query!("SELECT id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let client = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "client",
        status: "active",
        name: "Cliente da migração",
    })
    .await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(client.id) }).await?;
    let bank = finance::create_account(
        firm.id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta de migração",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2026-01-01",
            audit_user_id: admin.id,
        },
    )
    .await?;
    let holding = finance::create_account(
        firm.id,
        finance::NewAccount {
            kind: "transitoria_terceiros",
            name: "Custódia de migração",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2026-01-01",
            audit_user_id: admin.id,
        },
    )
    .await?;
    let inactive_account = finance::create_account(
        firm.id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta inativa de migração",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2026-01-01",
            audit_user_id: admin.id,
        },
    )
    .await?;
    query!("UPDATE finance_accounts SET active=false WHERE firm_id={firm.id} AND id={inactive_account}")
        .update()
        .await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let expense = category(firm.id, "custas_adiantadas").await?;
    let canceled_title = finance::create_titles(
        firm.id,
        finance::NewTitle {
            kind: "receber",
            category_id: revenue,
            default_account_id: None,
            contact_id: Some(client.id),
            legal_case_id: Some(legal_case.id),
            description: "Título legado cancelado",
            document_number: None,
            issued_on: "2026-01-01",
            due_on: "2026-02-01",
            competence_month: "2026-01-01",
            amount_cents: 1_000,
            installments: 1,
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?[0];
    finance::cancel_title(firm.id, canceled_title, "Motivo legado do título", admin.id).await?;
    let unsettled_title = finance::create_titles(
        firm.id,
        finance::NewTitle {
            kind: "receber",
            category_id: revenue,
            default_account_id: None,
            contact_id: Some(client.id),
            legal_case_id: Some(legal_case.id),
            description: "Título aberto para validar a guarda",
            document_number: None,
            issued_on: "2026-01-01",
            due_on: "2026-02-01",
            competence_month: "2026-01-01",
            amount_cents: 2_000,
            installments: 1,
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?[0];
    let original_entry = finance::create_entry(
        firm.id,
        finance::NewEntry {
            account_id: bank,
            category_id: revenue,
            amount_cents: 1_000,
            direction: "entrada",
            occurred_on: "2026-01-01",
            competence_month: "2026-01-01",
            description: "Receita para estorno legado",
            contact_id: Some(client.id),
            legal_case_id: Some(legal_case.id),
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let reversal_id = finance::reverse_entry(
        firm.id,
        original_entry,
        "Motivo legado do estorno",
        membership_id,
        admin.id,
        "2026-01-02",
    )
    .await?;
    let encrypted_description = crypt::encrypt_string("Atividade de fatura da migração")?;
    let time_entry_id = query!("INSERT INTO time_entries(firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
        VALUES({firm.id},{membership_id},{legal_case.id},'2026-01-01',60,{encrypted_description},true,'aprovado',1_000,'associado_pleno') RETURNING id")
        .scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))?;
    let invoice_id = invoicing::create_draft(
        firm.id,
        client.id,
        &[time_entry_id],
        "2026-01-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    invoicing::emit(firm.id, invoice_id, revenue, "2026-02-01", "2026-01-02", admin.id).await?;
    invoicing::cancel(firm.id, invoice_id, "Motivo legado da fatura", admin.id).await?;
    let authorization_id = client_funds::create_fee_authorization(
        firm.id,
        client.id,
        Some(legal_case.id),
        "clausula_contratual",
        "Referência legada de autorização",
        Some("Cláusula de retenção legada."),
        None,
        membership_id,
        admin.id,
    )
    .await?;
    let receipt_id = client_funds::create_receipt(
        firm.id,
        client_funds::NewReceipt {
            contact_id: client.id,
            legal_case_id: Some(legal_case.id),
            origin: "levantamento",
            gross_cents: 1_000,
            cleared_on: "2026-01-03",
            description: "Recibo para prestação legada",
            account_id: holding,
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: bank,
            destination_account_id: bank,
            transferred_on: "2026-01-04",
            proof_reference: "Referência legada do comprovante",
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?;

    let migration: laravel::Result<()> = db::transaction(async |tx| {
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
        tx.query("UPDATE finance_titles SET cancellation_reason='Motivo legado do título' WHERE firm_id=$1 AND status='cancelado'")
            .bind(firm.id).update().await?;
        tx.query("UPDATE finance_entries SET reversal_reason='Motivo legado do estorno' WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(reversal_id).update().await?;
        tx.query("UPDATE invoices SET cancellation_reason='Motivo legado da fatura' WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(invoice_id).update().await?;
        tx.query("UPDATE fee_retention_authorizations SET document_reference='Referência legada de autorização' WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(authorization_id).update().await?;
        tx.query("UPDATE client_fund_statements SET proof_reference='Referência legada do comprovante' WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(statement_id).update().await?;
        for sql in [
            "ALTER TABLE finance_titles ADD CONSTRAINT legacy_title_reason_check CHECK ((status='cancelado')=(cancellation_reason IS NOT NULL))",
            "ALTER TABLE finance_entries ADD CONSTRAINT legacy_entry_reason_check CHECK ((reverses_entry_id IS NULL)=(reversal_reason IS NULL))",
            "ALTER TABLE invoices ADD CONSTRAINT legacy_invoice_reason_check CHECK ((status='cancelada')=(cancellation_reason IS NOT NULL))",
        ] {
            tx.query(sql).statement().await?;
        }
        finance_reason_migration::migrate(tx).await?;

        for (table, column) in [
            ("finance_titles", "cancellation_reason"), ("finance_entries", "reversal_reason"),
            ("invoices", "cancellation_reason"), ("fee_retention_authorizations", "document_reference"),
            ("client_fund_statements", "proof_reference"),
        ] {
            let count = tx.query("SELECT count(*) FROM information_schema.columns WHERE table_schema=current_schema() AND table_name=$1 AND column_name=$2")
                .bind(table).bind(column).scalar::<i64>().await?.unwrap_or(0);
            assert_eq!(count, 0, "legacy plaintext column remains: {table}.{column}");
        }
        let title_reason = tx.query("SELECT cancellation_reason_encrypted FROM finance_titles WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(canceled_title).scalar::<Encrypted<String>>().await?.ok_or_else(|| laravel::abort(500))?;
        let entry_reason = tx.query("SELECT reversal_reason_encrypted FROM finance_entries WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(reversal_id).scalar::<Encrypted<String>>().await?.ok_or_else(|| laravel::abort(500))?;
        let invoice_reason = tx.query("SELECT cancellation_reason_encrypted FROM invoices WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(invoice_id).scalar::<Encrypted<String>>().await?.ok_or_else(|| laravel::abort(500))?;
        let authorization_reference = tx.query("SELECT document_reference_encrypted FROM fee_retention_authorizations WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(authorization_id).scalar::<Encrypted<String>>().await?.ok_or_else(|| laravel::abort(500))?;
        let proof_reference = tx.query("SELECT proof_reference_encrypted FROM client_fund_statements WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(statement_id).scalar::<Encrypted<String>>().await?.ok_or_else(|| laravel::abort(500))?;
        assert_eq!(title_reason.as_str(), "Motivo legado do título");
        assert_eq!(entry_reason.as_str(), "Motivo legado do estorno");
        assert_eq!(invoice_reason.as_str(), "Motivo legado da fatura");
        assert_eq!(authorization_reference.as_str(), "Referência legada de autorização");
        assert_eq!(proof_reference.as_str(), "Referência legada do comprovante");

        let inactive_default_guard = format!("DO $guard$ DECLARE rejected BOOLEAN := FALSE; BEGIN
                BEGIN
                    INSERT INTO finance_titles(firm_id,kind,category_id,default_account_id,description,issued_on,due_on,competence_month,amount_cents,created_by)
                    VALUES ({},'receber',{},{},'Título inválido de teste','2026-01-01','2026-02-01','2026-01-01',100,{});
                EXCEPTION WHEN OTHERS THEN
                    IF SQLERRM='default account must be active' THEN rejected:=TRUE; ELSE RAISE; END IF;
                END;
                IF NOT rejected THEN RAISE EXCEPTION 'inactive default account guard did not reject'; END IF;
            END $guard$;", firm.id, revenue, inactive_account, membership_id);
        tx.query(AssertSqlSafe(inactive_default_guard)).statement().await?;

        let incompatible_category_guard = format!("DO $guard$ DECLARE rejected BOOLEAN := FALSE; BEGIN
                BEGIN
                    UPDATE finance_titles SET category_id={} WHERE firm_id={} AND id={};
                EXCEPTION WHEN OTHERS THEN
                    IF SQLERRM='finance title requires an active compatible category' THEN rejected:=TRUE; ELSE RAISE; END IF;
                END;
                IF NOT rejected THEN RAISE EXCEPTION 'incompatible category guard did not reject'; END IF;
            END $guard$;", expense, firm.id, unsettled_title);
        tx.query(AssertSqlSafe(incompatible_category_guard)).statement().await?;
        Err(laravel::abort(409))
    }).await;
    match migration {
        Err(error) if error.status() == 409 => {}
        Err(error) => panic!("migration test failed before intentional rollback: {error:?}"),
        Ok(()) => panic!("migration test transaction unexpectedly committed"),
    }
    Ok(())
}
