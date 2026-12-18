use laravel::crypt;
use laravel::db::{self, Transaction};
use serde_json::json;

use super::helpers::invalid;
use super::{ImportResult, ParsedStatement, StatementLine};

pub async fn import_statement(
    firm_id: i64,
    account_id: i64,
    parsed: ParsedStatement,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<ImportResult> {
    let encrypted_lines = parsed
        .lines
        .iter()
        .map(|line| Ok((line, crypt::encrypt_string(&line.memo)?)))
        .collect::<laravel::Result<Vec<_>>>()?;
    db::transaction(async |tx| {
        import_statement_tx(
            tx,
            firm_id,
            account_id,
            &parsed,
            encrypted_lines,
            created_by,
            audit_user_id,
        )
        .await
    })
    .await
}

async fn import_statement_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    account_id: i64,
    parsed: &ParsedStatement,
    encrypted_lines: Vec<(&StatementLine, String)>,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<ImportResult> {
    let line_count = parsed.lines.len();
    validate_import_tx(tx, firm_id, account_id, parsed).await?;
    let import_id = insert_import_row_tx(tx, firm_id, account_id, parsed, created_by).await?;
    let imported = insert_statement_lines_tx(tx, firm_id, account_id, import_id, encrypted_lines).await?;
    let skipped = line_count as i64 - imported;
    tx.query(
        "INSERT INTO activity_log (firm_id, user_id, action, subject_type, subject_id, metadata, created_at)
             VALUES ($1, $2, 'bank_reconciliation.imported', 'BankStatementImport', $3, $4, now())",
    )
    .bind(firm_id)
    .bind(audit_user_id)
    .bind(import_id)
    .bind(json!({"kind": parsed.file_kind, "line_count": line_count, "imported": imported, "skipped": skipped}))
    .insert()
    .await?;
    Ok(ImportResult {
        import_id,
        imported,
        skipped,
    })
}

/// Checks the firm, the selected account and that the file's account number (if any) matches it.
async fn validate_import_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    account_id: i64,
    parsed: &ParsedStatement,
) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id = $1 FOR SHARE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    let account = tx
        .query("SELECT active, account_number_last4 FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE")
        .bind(firm_id)
        .bind(account_id)
        .select_one_as::<(bool, Option<String>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !account.0 {
        return Err(invalid("account_id", "Selecione uma conta bancária ativa."));
    }
    if !parsed.currency.eq_ignore_ascii_case("BRL") {
        return Err(invalid("statement", "O arquivo deve estar em BRL."));
    }
    if let (Some(bank_id), Some(last4)) = (&parsed.bank_account_id, &account.1) {
        if !bank_account_matches(bank_id, last4) {
            return Err(invalid(
                "statement",
                "A conta informada no arquivo não corresponde à conta selecionada.",
            ));
        }
    }
    Ok(())
}

/// The file's account number must end in the selected account's stored last four digits.
fn bank_account_matches(bank_account_id: &str, account_last4: &str) -> bool {
    let digits = bank_account_id
        .chars()
        .filter(|character| character.is_ascii_digit())
        .collect::<String>();
    digits.len() >= 4 && &digits[digits.len() - 4..] == account_last4
}

async fn insert_import_row_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    account_id: i64,
    parsed: &ParsedStatement,
    created_by: i64,
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO bank_statement_imports (firm_id, account_id, period_from, period_to,
                 file_kind, line_count, closing_balance_cents, closing_balance_date, created_by)
                 VALUES ($1, $2, $3::date, $4::date, $5, $6, $7, $8::date, $9) RETURNING id",
    )
    .bind(firm_id)
    .bind(account_id)
    .bind(&parsed.period_from)
    .bind(&parsed.period_to)
    .bind(parsed.file_kind)
    .bind(parsed.lines.len() as i32)
    .bind(parsed.closing_balance_cents)
    .bind(parsed.closing_balance_date.as_deref())
    .bind(created_by)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

/// Inserts each line, skipping those whose bank transaction id already exists. Returns the imported count.
async fn insert_statement_lines_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    account_id: i64,
    import_id: i64,
    encrypted_lines: Vec<(&StatementLine, String)>,
) -> laravel::Result<i64> {
    let mut imported = 0_i64;
    for (line, memo_encrypted) in encrypted_lines {
        let inserted = tx
            .query(
                "INSERT INTO bank_statement_lines (firm_id, import_id, account_id, posted_on,
                     amount_cents, bank_txn_id, memo_encrypted)
                     VALUES ($1, $2, $3, $4::date, $5, $6, $7)
                     ON CONFLICT (firm_id, account_id, bank_txn_id) DO NOTHING RETURNING id",
            )
            .bind(firm_id)
            .bind(import_id)
            .bind(account_id)
            .bind(&line.posted_on)
            .bind(line.amount_cents)
            .bind(&line.bank_txn_id)
            .bind(memo_encrypted)
            .scalar::<i64>()
            .await?;
        imported += i64::from(inserted.is_some());
    }
    Ok(imported)
}
