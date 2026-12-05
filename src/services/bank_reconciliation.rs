//! Bank statement parsing and reconciliation operations for issue #49.
use laravel::crypt;
use laravel::crypt::Encrypted;
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::services::finance::{self, NewEntry};

pub const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_STATEMENT_LINES: usize = 5_000;

#[derive(Clone, Copy, Debug)]
pub struct StatementParseError;

#[derive(Clone, Debug)]
pub struct StatementLine {
    pub posted_on: String,
    pub amount_cents: i64,
    pub bank_txn_id: String,
    pub memo: String,
}

#[derive(Debug)]
pub struct ParsedStatement {
    pub file_kind: &'static str,
    pub period_from: String,
    pub period_to: String,
    pub closing_balance_cents: Option<i64>,
    pub lines: Vec<StatementLine>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct ImportResult {
    pub import_id: i64,
    pub imported: i64,
    pub skipped: i64,
}

#[derive(Debug, Serialize)]
pub struct StatementLineView {
    pub id: i64,
    pub posted_on: String,
    pub amount_cents: String,
    pub memo: String,
    pub status: String,
    pub ignored_reason: Option<String>,
    pub suggestions: Vec<Suggestion>,
    pub matched_entry_id: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Suggestion {
    pub entry_id: i64,
    pub occurred_on: String,
    pub amount_cents: String,
    pub direction: String,
    pub description: String,
    pub date_distance: i32,
}

#[derive(FromRow)]
struct StoredSuggestion {
    entry_id: i64,
    occurred_on: String,
    amount_cents: String,
    direction: String,
    description: Encrypted<String>,
    date_distance: i32,
}

#[derive(FromRow)]
struct StoredStatementLine {
    id: i64,
    posted_on: String,
    amount_cents: i64,
    memo_encrypted: Encrypted<String>,
    status: String,
    ignored_reason: Option<String>,
    matched_entry_id: Option<i64>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct Summary {
    pub ledger_balance_cents: String,
    pub statement_balance_cents: Option<String>,
    pub difference_cents: Option<String>,
    pub pending_count: i64,
    pub reconciled_count: i64,
    pub ignored_count: i64,
    pub unmatched_entry_count: i64,
}

#[derive(Debug, Serialize)]
pub struct ReconciliationEntry {
    pub id: i64,
    pub account_id: i64,
    pub category_id: i64,
    pub amount_cents: String,
    pub direction: String,
    pub occurred_on: String,
    pub description: String,
    pub reverses_entry_id: Option<i64>,
}

/// Accepts strict OFX 1.x SGML / 2.x XML or the documented three-column pt-BR CSV layout.
pub fn parse_statement(bytes: &[u8]) -> Result<ParsedStatement, StatementParseError> {
    if bytes.is_empty() || bytes.len() > MAX_FILE_BYTES {
        return Err(StatementParseError);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| StatementParseError)?;
    if text.lines().count() > MAX_STATEMENT_LINES + 2 {
        return Err(StatementParseError);
    }
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    if trimmed.starts_with("OFXHEADER:") || trimmed.starts_with("<?xml") || trimmed.starts_with("<OFX") {
        parse_ofx(trimmed)
    } else {
        parse_csv(trimmed)
    }
}

fn parse_ofx(text: &str) -> Result<ParsedStatement, StatementParseError> {
    if !text.to_ascii_uppercase().contains("<OFX") {
        return Err(StatementParseError);
    }
    let upper = text.to_ascii_uppercase();
    let file_kind = if upper.starts_with("<?XML") {
        "ofx_xml"
    } else {
        "ofx_sgml"
    };
    let blocks = extract_blocks(text, "STMTTRN")?;
    if blocks.is_empty() || blocks.len() > MAX_STATEMENT_LINES {
        return Err(StatementParseError);
    }
    let mut lines = Vec::with_capacity(blocks.len());
    for (index, block) in blocks.iter().enumerate() {
        let posted_on =
            parse_ofx_date(&tag_value(block, "DTPOSTED").ok_or(StatementParseError)?).ok_or(StatementParseError)?;
        let amount_cents =
            parse_ofx_amount(&tag_value(block, "TRNAMT").ok_or(StatementParseError)?).ok_or(StatementParseError)?;
        if amount_cents == 0 {
            return Err(StatementParseError);
        }
        let bank_txn_id = tag_value(block, "FITID").ok_or(StatementParseError)?.trim().to_owned();
        if bank_txn_id.is_empty() || bank_txn_id.len() > 255 {
            return Err(StatementParseError);
        }
        let memo = ["MEMO", "NAME", "PAYEE"]
            .iter()
            .find_map(|tag| tag_value(block, tag))
            .unwrap_or_default();
        lines.push(StatementLine {
            posted_on,
            amount_cents,
            bank_txn_id,
            memo: truncate_chars(memo.trim(), 255),
        });
        let _ = index;
    }
    let ledger = find_block(text, "LEDGERBAL");
    let closing_balance_cents = ledger
        .and_then(|block| tag_value(block, "BALAMT"))
        .and_then(|value| parse_ofx_amount(&value));
    if ledger.is_some() && closing_balance_cents.is_none() {
        return Err(StatementParseError);
    }
    let (period_from, period_to) = period(&lines)?;
    Ok(ParsedStatement {
        file_kind,
        period_from,
        period_to,
        closing_balance_cents,
        lines,
    })
}

fn parse_csv(text: &str) -> Result<ParsedStatement, StatementParseError> {
    let mut rows = text.lines();
    if rows.next().ok_or(StatementParseError)? != "data;descricao;valor" {
        return Err(StatementParseError);
    }
    let mut lines = Vec::new();
    let mut occurrences = std::collections::HashMap::<(String, i64, String), usize>::new();
    for row in rows {
        if row.is_empty() || lines.len() >= MAX_STATEMENT_LINES {
            return Err(StatementParseError);
        }
        let fields = parse_semicolon_row(row)?;
        if fields.len() != 3 {
            return Err(StatementParseError);
        }
        let posted_on = parse_pt_date(&fields[0]).ok_or(StatementParseError)?;
        let description = truncate_chars(fields[1].trim(), 255);
        let amount_cents = parse_signed_brl(&fields[2]).ok_or(StatementParseError)?;
        if amount_cents == 0 {
            return Err(StatementParseError);
        }
        let key = (posted_on.clone(), amount_cents, description.clone());
        let occurrence = occurrences.entry(key.clone()).or_default();
        let mut hash = Sha256::new();
        hash.update(key.0.as_bytes());
        hash.update([0]);
        hash.update(key.1.to_be_bytes());
        hash.update([0]);
        hash.update(key.2.as_bytes());
        hash.update([0]);
        hash.update((*occurrence as u64).to_be_bytes());
        *occurrence += 1;
        lines.push(StatementLine {
            posted_on,
            amount_cents,
            bank_txn_id: format!("csv:{}", hex::encode(hash.finalize())),
            memo: description,
        });
    }
    if lines.is_empty() || lines.len() > MAX_STATEMENT_LINES {
        return Err(StatementParseError);
    }
    let (period_from, period_to) = period(&lines)?;
    Ok(ParsedStatement {
        file_kind: "csv",
        period_from,
        period_to,
        closing_balance_cents: None,
        lines,
    })
}

fn parse_semicolon_row(row: &str) -> Result<Vec<String>, StatementParseError> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut chars = row.chars().peekable();
    let mut quoted = false;
    let mut closed_quote = false;
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                    closed_quote = true;
                }
            } else {
                field.push(ch);
            }
        } else if ch == ';' {
            fields.push(std::mem::take(&mut field));
            closed_quote = false;
        } else if ch == '"' && field.is_empty() && !closed_quote {
            quoted = true;
        } else if closed_quote {
            return Err(StatementParseError);
        } else {
            field.push(ch);
        }
    }
    if quoted {
        return Err(StatementParseError);
    }
    fields.push(field);
    Ok(fields)
}

fn parse_signed_brl(value: &str) -> Option<i64> {
    if let Some(magnitude) = value.strip_prefix('-') {
        finance::parse_brl_cents(magnitude)?.checked_neg()
    } else {
        finance::parse_brl_cents(value)
    }
}

fn parse_ofx_amount(value: &str) -> Option<i64> {
    let value = value.trim();
    let (negative, magnitude) = if let Some(magnitude) = value.strip_prefix('-') {
        (true, magnitude)
    } else {
        (false, value)
    };
    if magnitude.contains(',') {
        return None;
    }
    let normalized = if let Some((reais, cents)) = magnitude.split_once('.') {
        if cents.is_empty() || cents.len() > 2 || !cents.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        format!("{reais},{cents}")
    } else {
        magnitude.to_owned()
    };
    let cents = finance::parse_brl_cents(&normalized)?;
    if negative { cents.checked_neg() } else { Some(cents) }
}

fn parse_ofx_date(value: &str) -> Option<String> {
    let value = value.trim();
    let date = value.get(..8)?;
    if !date.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let result = format!("{}-{}-{}", &date[..4], &date[4..6], &date[6..8]);
    valid_iso_date(&result).then_some(result)
}

fn parse_pt_date(value: &str) -> Option<String> {
    let mut parts = value.split('/');
    let day = parts.next()?;
    let month = parts.next()?;
    let year = parts.next()?;
    if parts.next().is_some() || day.len() != 2 || month.len() != 2 || year.len() != 4 {
        return None;
    }
    let result = format!("{year}-{month}-{day}");
    valid_iso_date(&result).then_some(result)
}

fn valid_iso_date(value: &str) -> bool {
    let mut parts = value.split('-');
    let (Some(year), Some(month), Some(day), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (year.parse::<u32>(), month.parse::<u32>(), day.parse::<u32>()) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    (1..=max_day).contains(&day)
}

fn extract_blocks<'a>(text: &'a str, name: &str) -> Result<Vec<&'a str>, StatementParseError> {
    let upper = text.to_ascii_uppercase();
    let start_tag = format!("<{name}");
    let end_tag = format!("</{name}>");
    let mut blocks = Vec::new();
    let mut offset = 0;
    while let Some(relative_start) = upper[offset..].find(&start_tag) {
        let start = offset + relative_start;
        let boundary = upper
            .as_bytes()
            .get(start + start_tag.len())
            .copied()
            .ok_or(StatementParseError)?;
        if boundary != b'>' && !boundary.is_ascii_whitespace() {
            offset = start + start_tag.len();
            continue;
        }
        let content_start = upper[start..].find('>').ok_or(StatementParseError)? + start + 1;
        let relative_end = upper[content_start..].find(&end_tag).ok_or(StatementParseError)?;
        let end = content_start + relative_end;
        blocks.push(&text[content_start..end]);
        offset = end + end_tag.len();
    }
    Ok(blocks)
}

fn find_block<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    extract_blocks(text, name).ok()?.into_iter().next()
}

fn tag_value(block: &str, name: &str) -> Option<String> {
    let upper = block.to_ascii_uppercase();
    let start = upper.find(&format!("<{name}>"))? + name.len() + 2;
    let tail = &block[start..];
    let end = tail.find(['<', '\r', '\n']).unwrap_or(tail.len());
    let value = tail[..end].trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn truncate_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

fn period(lines: &[StatementLine]) -> Result<(String, String), StatementParseError> {
    let min = lines
        .iter()
        .map(|line| line.posted_on.as_str())
        .min()
        .ok_or(StatementParseError)?;
    let max = lines
        .iter()
        .map(|line| line.posted_on.as_str())
        .max()
        .ok_or(StatementParseError)?;
    Ok((min.to_owned(), max.to_owned()))
}

pub async fn import_statement(
    firm_id: i64,
    account_id: i64,
    parsed: ParsedStatement,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<ImportResult> {
    let line_count = parsed.lines.len();
    let encrypted_lines = parsed
        .lines
        .iter()
        .map(|line| Ok((line, crypt::encrypt_string(&line.memo)?)))
        .collect::<laravel::Result<Vec<_>>>()?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id = $1 FOR SHARE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        let active = tx
            .query("SELECT active FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE")
            .bind(firm_id)
            .bind(account_id)
            .scalar::<bool>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if !active {
            return Err(invalid("account_id", "Selecione uma conta bancária ativa."));
        }
        let import_id = tx
            .query(
                "INSERT INTO bank_statement_imports (firm_id, account_id, period_from, period_to,
                 file_kind, line_count, closing_balance_cents, created_by)
                 VALUES ($1, $2, $3::date, $4::date, $5, $6, $7, $8) RETURNING id",
            )
            .bind(firm_id)
            .bind(account_id)
            .bind(&parsed.period_from)
            .bind(&parsed.period_to)
            .bind(parsed.file_kind)
            .bind(line_count as i32)
            .bind(parsed.closing_balance_cents)
            .bind(created_by)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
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
    })
    .await
}

pub async fn statement_lines(firm_id: i64, account_id: i64, status: &str) -> laravel::Result<Vec<StatementLineView>> {
    let rows = db::query!(
        "SELECT l.id, l.posted_on::text AS posted_on, l.amount_cents, l.memo_encrypted,
        l.status, l.ignored_reason,
        (SELECT m.entry_id FROM bank_reconciliation_matches m WHERE m.firm_id = l.firm_id
         AND m.line_id = l.id AND m.unmatched_at IS NULL) AS matched_entry_id
        FROM bank_statement_lines l WHERE l.firm_id = {firm_id} AND l.account_id = {account_id}
        AND l.status = {status} ORDER BY l.posted_on DESC, l.id DESC LIMIT 500"
    )
    .select_as::<StoredStatementLine>()
    .await?;
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let suggestions = if row.status == "pendente" {
            suggestions(firm_id, row.id).await?
        } else {
            Vec::new()
        };
        result.push(StatementLineView {
            id: row.id,
            posted_on: row.posted_on,
            amount_cents: row.amount_cents.to_string(),
            memo: row.memo_encrypted.as_str().to_owned(),
            status: row.status,
            ignored_reason: row.ignored_reason,
            suggestions,
            matched_entry_id: row.matched_entry_id,
        });
    }
    Ok(result)
}

async fn suggestions(firm_id: i64, line_id: i64) -> laravel::Result<Vec<Suggestion>> {
    let rows = db::query!(
        "SELECT e.id AS entry_id, e.occurred_on::text AS occurred_on, e.amount_cents::text AS amount_cents,
        e.direction, e.description, abs(e.occurred_on - l.posted_on)::integer AS date_distance
        FROM bank_statement_lines l JOIN finance_entries e ON e.firm_id = l.firm_id
        AND e.account_id = l.account_id AND e.amount_cents = abs(l.amount_cents)
        AND ((l.amount_cents > 0 AND e.direction = 'entrada') OR (l.amount_cents < 0 AND e.direction = 'saida'))
        AND e.occurred_on BETWEEN l.posted_on - 3 AND l.posted_on + 3
        WHERE l.firm_id = {firm_id} AND l.id = {line_id} AND l.status = 'pendente'
        AND e.reverses_entry_id IS NULL
        AND NOT EXISTS (SELECT 1 FROM finance_entries r WHERE r.firm_id = e.firm_id AND r.reverses_entry_id = e.id)
        AND NOT EXISTS (SELECT 1 FROM bank_reconciliation_matches m WHERE m.firm_id = e.firm_id
            AND m.entry_id = e.id AND m.unmatched_at IS NULL)
        ORDER BY abs(e.occurred_on - l.posted_on), e.id LIMIT 5"
    )
    .select_as::<StoredSuggestion>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| Suggestion {
            entry_id: row.entry_id,
            occurred_on: row.occurred_on,
            amount_cents: row.amount_cents,
            direction: row.direction,
            description: row.description.as_str().to_owned(),
            date_distance: row.date_distance,
        })
        .collect())
}

pub async fn reconciliation_entry(firm_id: i64, entry_id: i64) -> laravel::Result<Option<ReconciliationEntry>> {
    let row = db::query!(
        "SELECT id, account_id, category_id, amount_cents::text AS amount_cents, direction,
        occurred_on::text AS occurred_on, description, reverses_entry_id
        FROM finance_entries WHERE firm_id = {firm_id} AND id = {entry_id}"
    )
    .select_as::<StoredReconciliationEntry>()
    .await?
    .into_iter()
    .next();
    Ok(row.map(|row| ReconciliationEntry {
        id: row.id,
        account_id: row.account_id,
        category_id: row.category_id,
        amount_cents: row.amount_cents,
        direction: row.direction,
        occurred_on: row.occurred_on,
        description: row.description.as_str().to_owned(),
        reverses_entry_id: row.reverses_entry_id,
    }))
}

#[derive(FromRow)]
struct StoredReconciliationEntry {
    id: i64,
    account_id: i64,
    category_id: i64,
    amount_cents: String,
    direction: String,
    occurred_on: String,
    description: Encrypted<String>,
    reverses_entry_id: Option<i64>,
}

pub async fn confirm_match(
    firm_id: i64,
    line_id: i64,
    entry_id: i64,
    matched_by: i64,
    audit_user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let initial = tx.query("SELECT account_id FROM bank_statement_lines WHERE firm_id = $1 AND id = $2")
            .bind(firm_id).bind(line_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        let entry = tx.query("SELECT category_id, account_id FROM finance_entries WHERE firm_id = $1 AND id = $2")
            .bind(firm_id).bind(entry_id).select_one_as::<(i64, i64)>().await?.ok_or_else(|| laravel::abort(404))?;
        tx.query("SELECT id FROM firms WHERE id = $1 FOR SHARE").bind(firm_id).select_as::<(i64,)>().await?;
        tx.query("SELECT id FROM finance_categories WHERE firm_id = $1 AND id = $2 FOR SHARE")
            .bind(firm_id).bind(entry.0).select_as::<(i64,)>().await?;
        tx.query("SELECT id FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE")
            .bind(firm_id).bind(initial).select_as::<(i64,)>().await?;
        tx.query("SELECT id FROM finance_entries WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id).bind(entry_id).select_as::<(i64,)>().await?;
        let line = tx.query("SELECT account_id, amount_cents, status FROM bank_statement_lines WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id).bind(line_id).select_one_as::<(i64, i64, String)>().await?.ok_or_else(|| laravel::abort(404))?;
        let target = tx.query("SELECT account_id, amount_cents, direction, reverses_entry_id FROM finance_entries WHERE firm_id = $1 AND id = $2")
            .bind(firm_id).bind(entry_id).select_one_as::<(i64, i64, String, Option<i64>)>().await?.ok_or_else(|| laravel::abort(404))?;
        if line.2 != "pendente" || line.0 != target.0 || line.1.checked_abs() != Some(target.1)
            || (line.1 > 0) != (target.2 == "entrada") || target.3.is_some() {
            return Err(invalid("entry_id", "O lançamento não corresponde a esta linha bancária."));
        }
        tx.query("INSERT INTO bank_reconciliation_matches (firm_id, account_id, line_id, entry_id, matched_by) VALUES ($1, $2, $3, $4, $5)")
            .bind(firm_id).bind(initial).bind(line_id).bind(entry_id).bind(matched_by).insert().await?;
        audit(tx, firm_id, audit_user_id, "bank_reconciliation.matched", "BankStatementLine", line_id,
            json!({"kind":"match", "entry_id":entry_id})).await?;
        Ok(())
    }).await
}

pub async fn create_from_line(
    firm_id: i64,
    line_id: i64,
    category_id: i64,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        let line = tx.query("SELECT account_id, posted_on::text, amount_cents, memo_encrypted FROM bank_statement_lines WHERE firm_id = $1 AND id = $2")
            .bind(firm_id).bind(line_id).select_one_as::<(i64, String, i64, Encrypted<String>)>().await?.ok_or_else(|| laravel::abort(404))?;
        let direction = if line.2 > 0 { "entrada" } else { "saida" };
        let amount_cents = line.2.checked_abs().ok_or_else(|| invalid("amount", "O valor da linha é inválido."))?;
        let competence_month = format!("{}-01", &line.1[..7]);
        let description = line.3.as_str().to_owned();
        let entry_id = finance::create_entry_tx(tx, firm_id, NewEntry {
            account_id: line.0,
            category_id,
            amount_cents,
            direction,
            occurred_on: &line.1,
            competence_month: &competence_month,
            description: &description,
            contact_id: None,
            legal_case_id: None,
            created_by,
            audit_user_id,
        }).await?;
        tx.query("SELECT id FROM finance_entries WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id).bind(entry_id).select_as::<(i64,)>().await?;
        let status = tx.query("SELECT status FROM bank_statement_lines WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id).bind(line_id).scalar::<String>().await?.ok_or_else(|| laravel::abort(404))?;
        if status != "pendente" {
            return Err(invalid("line_id", "Esta linha bancária não está pendente."));
        }
        tx.query("INSERT INTO bank_reconciliation_matches (firm_id, account_id, line_id, entry_id, matched_by) VALUES ($1, $2, $3, $4, $5)")
            .bind(firm_id).bind(line.0).bind(line_id).bind(entry_id).bind(created_by).insert().await?;
        audit(tx, firm_id, audit_user_id, "bank_reconciliation.created_entry", "BankStatementLine", line_id,
            json!({"kind":"entry_created", "entry_id":entry_id})).await?;
        Ok(entry_id)
    }).await
}

pub async fn ignore_line(
    firm_id: i64,
    line_id: i64,
    reason: &str,
    ignored: bool,
    audit_user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id = $1 FOR SHARE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?;
        let line = tx
            .query("SELECT account_id FROM bank_statement_lines WHERE firm_id = $1 AND id = $2")
            .bind(firm_id)
            .bind(line_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        tx.query("SELECT id FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE")
            .bind(firm_id)
            .bind(line)
            .select_as::<(i64,)>()
            .await?;
        let status = tx
            .query("SELECT status FROM bank_statement_lines WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(line_id)
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let (new_status, new_reason) = if ignored {
            if status != "pendente" {
                return Err(invalid("line_id", "Somente linhas pendentes podem ser ignoradas."));
            }
            if reason.trim().is_empty() || reason.chars().count() > 160 {
                return Err(invalid("reason", "Informe um motivo com até 160 caracteres."));
            }
            ("ignorado", Some(reason.trim()))
        } else {
            if status != "ignorado" {
                return Err(invalid("line_id", "Somente linhas ignoradas podem ser reativadas."));
            }
            ("pendente", None)
        };
        tx.query("UPDATE bank_statement_lines SET status = $1, ignored_reason = $2 WHERE firm_id = $3 AND id = $4")
            .bind(new_status)
            .bind(new_reason)
            .bind(firm_id)
            .bind(line_id)
            .update()
            .await?;
        audit(
            tx,
            firm_id,
            audit_user_id,
            if ignored {
                "bank_reconciliation.ignored"
            } else {
                "bank_reconciliation.unignored"
            },
            "BankStatementLine",
            line_id,
            json!({"kind":new_status}),
        )
        .await?;
        Ok(())
    })
    .await
}

pub async fn unmatch(firm_id: i64, line_id: i64, unmatched_by: i64, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let current = tx.query("SELECT account_id FROM bank_statement_lines WHERE firm_id = $1 AND id = $2")
            .bind(firm_id).bind(line_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        let target = tx.query("SELECT m.entry_id, e.category_id, e.account_id FROM bank_reconciliation_matches m JOIN finance_entries e ON e.firm_id = m.firm_id AND e.id = m.entry_id WHERE m.firm_id = $1 AND m.line_id = $2 AND m.unmatched_at IS NULL")
            .bind(firm_id).bind(line_id).select_one_as::<(i64, i64, i64)>().await?.ok_or_else(|| invalid("line_id", "Esta linha não possui conciliação ativa."))?;
        tx.query("SELECT id FROM firms WHERE id = $1 FOR SHARE").bind(firm_id).select_as::<(i64,)>().await?;
        tx.query("SELECT id FROM finance_categories WHERE firm_id = $1 AND id = $2 FOR SHARE").bind(firm_id).bind(target.1).select_as::<(i64,)>().await?;
        tx.query("SELECT id FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE").bind(firm_id).bind(current).select_as::<(i64,)>().await?;
        tx.query("SELECT id FROM finance_entries WHERE firm_id = $1 AND id = $2 FOR UPDATE").bind(firm_id).bind(target.0).select_as::<(i64,)>().await?;
        tx.query("SELECT id FROM bank_statement_lines WHERE firm_id = $1 AND id = $2 FOR UPDATE").bind(firm_id).bind(line_id).select_as::<(i64,)>().await?;
        let match_id = tx.query("SELECT id FROM bank_reconciliation_matches WHERE firm_id = $1 AND line_id = $2 AND unmatched_at IS NULL FOR UPDATE")
            .bind(firm_id).bind(line_id).scalar::<i64>().await?.ok_or_else(|| invalid("line_id", "Esta conciliação já foi desfeita."))?;
        tx.query("UPDATE bank_reconciliation_matches SET unmatched_by = $1, unmatched_at = now() WHERE firm_id = $2 AND id = $3")
            .bind(unmatched_by).bind(firm_id).bind(match_id).update().await?;
        tx.query("UPDATE bank_statement_lines SET status = 'pendente' WHERE firm_id = $1 AND id = $2")
            .bind(firm_id).bind(line_id).update().await?;
        audit(tx, firm_id, audit_user_id, "bank_reconciliation.unmatched", "BankStatementLine", line_id,
            json!({"kind":"unmatch", "match_id":match_id, "entry_id":target.0})).await?;
        Ok(())
    }).await
}

pub async fn summary(firm_id: i64, account_id: i64, from: &str, until: &str) -> laravel::Result<Summary> {
    db::query!(
        "WITH account AS (
            SELECT opening_balance_cents::numeric AS opening FROM finance_accounts WHERE firm_id = {firm_id} AND id = {account_id}
        ), balance AS (
            SELECT (a.opening + COALESCE(SUM(CASE e.direction WHEN 'entrada' THEN e.amount_cents ELSE -e.amount_cents END), 0))::text AS cents
            FROM account a LEFT JOIN finance_entries e ON e.firm_id = {firm_id} AND e.account_id = {account_id}
                AND e.occurred_on < (({until} || '-01')::date + INTERVAL '1 month') GROUP BY a.opening
        ), statement AS (
            SELECT closing_balance_cents::text AS cents FROM bank_statement_imports WHERE firm_id = {firm_id}
                AND account_id = {account_id} AND closing_balance_cents IS NOT NULL
                AND period_from < (({until} || '-01')::date + INTERVAL '1 month')
                AND period_to >= (({from} || '-01')::date)
            ORDER BY period_to DESC, id DESC LIMIT 1
        ), counts AS (
            SELECT count(*) FILTER (WHERE status = 'pendente') AS pending,
                count(*) FILTER (WHERE status = 'conciliado') AS reconciled,
                count(*) FILTER (WHERE status = 'ignorado') AS ignored
            FROM bank_statement_lines WHERE firm_id = {firm_id} AND account_id = {account_id}
                AND posted_on >= (({from} || '-01')::date) AND posted_on < (({until} || '-01')::date + INTERVAL '1 month')
        ), unmatched AS (
            SELECT count(*) AS amount FROM finance_entries e WHERE e.firm_id = {firm_id} AND e.account_id = {account_id}
                AND e.occurred_on >= (({from} || '-01')::date) AND e.occurred_on < (({until} || '-01')::date + INTERVAL '1 month')
                AND e.reverses_entry_id IS NULL
                AND NOT EXISTS (SELECT 1 FROM finance_entries r WHERE r.firm_id = e.firm_id AND r.reverses_entry_id = e.id)
                AND NOT EXISTS (SELECT 1 FROM bank_reconciliation_matches m WHERE m.firm_id = e.firm_id AND m.entry_id = e.id AND m.unmatched_at IS NULL)
        )
        SELECT balance.cents AS ledger_balance_cents, statement.cents AS statement_balance_cents,
            CASE WHEN statement.cents IS NULL THEN NULL ELSE (statement.cents::numeric - balance.cents::numeric)::text END AS difference_cents,
            counts.pending AS pending_count, counts.reconciled AS reconciled_count, counts.ignored AS ignored_count,
            unmatched.amount AS unmatched_entry_count
        FROM balance CROSS JOIN counts CROSS JOIN unmatched LEFT JOIN statement ON TRUE"
    )
    .select_one_as::<Summary>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

pub async fn rotate_memos() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.bank_statement_memo_rotation = 'on'")
            .statement()
            .await?;
        let rows = tx
            .query("SELECT firm_id, id, memo_encrypted FROM bank_statement_lines ORDER BY firm_id, id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>)>()
            .await?;
        let mut count = 0;
        for (firm_id, line_id, memo) in rows {
            if memo.uses_previous_key() {
                let encrypted = crypt::encrypt_string(memo.as_str())?;
                tx.query("UPDATE bank_statement_lines SET memo_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(encrypted)
                    .bind(firm_id)
                    .bind(line_id)
                    .update()
                    .await?;
                count += 1;
            }
        }
        Ok(count)
    })
    .await
}

async fn audit(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    user_id: i64,
    action: &str,
    subject_type: &str,
    subject_id: i64,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    tx.query("INSERT INTO activity_log (firm_id, user_id, action, subject_type, subject_id, metadata, created_at) VALUES ($1, $2, $3, $4, $5, $6, now())")
        .bind(firm_id).bind(user_id).bind(action).bind(subject_type).bind(subject_id).bind(metadata).insert().await?;
    Ok(())
}

fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
