//! Bank statement parsing and reconciliation operations for issue #49.
use laravel::crypt;
use laravel::crypt::Encrypted;
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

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
    pub closing_balance_date: Option<String>,
    pub currency: String,
    pub bank_account_id: Option<String>,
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
    pub matched_entry_description: Option<String>,
    pub matched_entry_case_reference: Option<String>,
    pub matched_entry_legal_case_id: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct StatementLinePage {
    pub lines: Vec<StatementLineView>,
    pub page: i64,
    pub last_page: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Suggestion {
    pub entry_id: i64,
    pub occurred_on: String,
    pub amount_cents: String,
    pub direction: String,
    pub description: String,
    pub date_distance: i32,
    pub legal_case_id: Option<i64>,
    pub case_reference: Option<String>,
}

#[derive(FromRow)]
struct StoredSuggestion {
    entry_id: i64,
    occurred_on: String,
    amount_cents: String,
    direction: String,
    description: Encrypted<String>,
    date_distance: i32,
    legal_case_id: Option<i64>,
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
    matched_description: Option<Encrypted<String>>,
    matched_legal_case_id: Option<i64>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct Summary {
    pub ledger_balance_cents: String,
    pub statement_ledger_balance_cents: Option<String>,
    pub statement_balance_cents: Option<String>,
    pub statement_balance_date: Option<String>,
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
    pub legal_case_id: Option<i64>,
    pub case_reference: Option<String>,
}

/// Accepts strict OFX 1.x SGML / 2.x XML or the documented three-column pt-BR CSV layout.
pub fn parse_statement(bytes: &[u8]) -> Result<ParsedStatement, StatementParseError> {
    if bytes.is_empty() || bytes.len() > MAX_FILE_BYTES {
        return Err(StatementParseError);
    }
    let header = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_uppercase();
    let text =
        if header.starts_with("OFXHEADER:") && (header.contains("CHARSET:1252") || header.contains("CHARSET=1252")) {
            decode_windows_1252(bytes)
        } else {
            std::str::from_utf8(bytes).map_err(|_| StatementParseError)?.to_owned()
        };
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

pub fn has_multiple_statement_accounts(bytes: &[u8]) -> bool {
    let upper = String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_FILE_BYTES)]).to_ascii_uppercase();
    count_aggregate_tags(&upper, "STMTRS") + count_aggregate_tags(&upper, "CCSTMTRS") > 1
}

fn parse_ofx(text: &str) -> Result<ParsedStatement, StatementParseError> {
    let upper = text.to_ascii_uppercase();
    let file_kind = if upper.starts_with("<?XML") {
        "ofx_xml"
    } else {
        "ofx_sgml"
    };
    if count_aggregate_tags(&upper, "OFX") != 1 || (file_kind == "ofx_xml" && !has_aggregate_close(&upper, "OFX")) {
        return Err(StatementParseError);
    }
    if file_kind == "ofx_xml" && extract_blocks(text, "OFX")?.len() != 1 {
        return Err(StatementParseError);
    }
    let statement_count = count_aggregate_tags(&upper, "STMTRS") + count_aggregate_tags(&upper, "CCSTMTRS");
    if statement_count != 1 {
        return Err(StatementParseError);
    }
    let statement_block = if count_aggregate_tags(&upper, "STMTRS") == 1 {
        find_block(text, "STMTRS")
    } else {
        find_block(text, "CCSTMTRS")
    }
    .ok_or(StatementParseError)?;
    let currency = tag_value(text, "CURDEF")
        .map(|value| decode_entities(&value))
        .transpose()?
        .unwrap_or_else(|| "BRL".to_owned());
    if !currency.eq_ignore_ascii_case("BRL") {
        return Err(StatementParseError);
    }
    if file_kind == "ofx_sgml" && !upper.starts_with("OFXHEADER:") {
        return Err(StatementParseError);
    }
    let bank_account_id = find_block(text, "BANKACCTFROM")
        .or_else(|| find_block(text, "CCACCTFROM"))
        .and_then(|block| tag_value(block, "ACCTID"))
        .map(|value| decode_entities(&value))
        .transpose()?;
    let list_blocks = extract_blocks(statement_block, "BANKTRANLIST")?;
    let blocks = list_blocks
        .iter()
        .flat_map(|block| extract_blocks(block, "STMTTRN").unwrap_or_default())
        .collect::<Vec<_>>();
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
        let bank_txn_id = decode_entities(&tag_value(block, "FITID").ok_or(StatementParseError)?)?
            .trim()
            .to_owned();
        if bank_txn_id.is_empty() || bank_txn_id.len() > 255 {
            return Err(StatementParseError);
        }
        let memo = ["MEMO", "NAME", "PAYEE"]
            .iter()
            .find_map(|tag| tag_value(block, tag))
            .unwrap_or_default();
        let memo = decode_entities(&memo)?;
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
    let closing_balance_date = ledger
        .and_then(|block| tag_value(block, "DTASOF"))
        .map(|value| parse_ofx_date(&value).ok_or(StatementParseError))
        .transpose()?;
    if ledger.is_some() && closing_balance_date.is_none() {
        return Err(StatementParseError);
    }
    if file_kind == "ofx_sgml" && (!has_aggregate_close(&upper, "OFX") || !has_aggregate_close(&upper, "STMTRS")) {
        return Err(StatementParseError);
    }
    let (period_from, period_to) = period(&lines)?;
    Ok(ParsedStatement {
        file_kind,
        period_from,
        period_to,
        closing_balance_cents,
        closing_balance_date,
        currency,
        bank_account_id,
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
        let normalized_description = decode_entities(&fields[1])?
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .nfc()
            .collect::<String>();
        let description = truncate_chars(&normalized_description, 255);
        let amount_cents = parse_signed_brl(&fields[2]).ok_or(StatementParseError)?;
        if amount_cents == 0 {
            return Err(StatementParseError);
        }
        let key = (posted_on.clone(), amount_cents, normalized_description.clone());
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
        closing_balance_date: None,
        currency: "BRL".to_owned(),
        bank_account_id: None,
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
    } else if let Some(magnitude) = value.strip_prefix('+') {
        finance::parse_brl_cents(magnitude)
    } else {
        finance::parse_brl_cents(value)
    }
}

fn parse_ofx_amount(value: &str) -> Option<i64> {
    let value = value.trim();
    let (negative, magnitude) = match value.as_bytes().first()? {
        b'-' => (true, &value[1..]),
        b'+' => (false, &value[1..]),
        _ => (false, value),
    };
    let (reais, cents) = if let Some((reais, cents)) = magnitude.split_once(['.', ',']) {
        if cents.is_empty() || cents.len() > 2 || !cents.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        (
            reais,
            if cents.len() == 1 {
                format!("{}0", cents)
            } else {
                cents.to_owned()
            },
        )
    } else {
        (magnitude, "00".to_owned())
    };
    if reais.is_empty() || !reais.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = reais
        .parse::<i128>()
        .ok()?
        .checked_mul(100)?
        .checked_add(cents.parse::<i128>().ok()?)?;
    let signed = if negative { -value } else { value };
    i64::try_from(signed).ok()
}

fn parse_ofx_date(value: &str) -> Option<String> {
    let value = value.trim();
    let (date_time, suffix) = if let Some(open) = value.find('[') {
        let inner = value.get(open + 1..)?.strip_suffix(']')?;
        (&value[..open], inner)
    } else {
        let offset = value
            .get(8..)?
            .find(['+', '-'])
            .map(|offset| offset + 8)
            .unwrap_or(value.len());
        (&value[..offset], &value[offset..])
    };
    if !valid_ofx_timezone(suffix) {
        return None;
    }
    let date = date_time.get(..8)?;
    if !date.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let rest = &date_time[8..];
    if !rest.is_empty() {
        let time = rest.get(..6)?;
        if !time.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let hour = time[..2].parse::<u32>().ok()?;
        let minute = time[2..4].parse::<u32>().ok()?;
        let second = time[4..6].parse::<u32>().ok()?;
        if hour > 23 || minute > 59 || second > 60 {
            return None;
        }
        if rest.len() > 6 {
            let fraction = rest.strip_prefix(&rest[..6])?.strip_prefix('.')?;
            if fraction.is_empty() || fraction.len() > 3 || !fraction.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
        }
    }
    let result = format!("{}-{}-{}", &date[..4], &date[4..6], &date[6..8]);
    valid_iso_date(&result).then_some(result)
}

fn valid_ofx_timezone(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    let value = value.strip_prefix(['+', '-']).unwrap_or("");
    let (hours, zone_valid) = if let Some((hours, zone)) = value.split_once(':') {
        (
            hours,
            !zone.is_empty() && zone.bytes().all(|byte| byte.is_ascii_alphanumeric()),
        )
    } else {
        (value, true)
    };
    !hours.is_empty()
        && hours.len() <= 2
        && hours.bytes().all(|b| b.is_ascii_digit())
        && hours.parse::<u32>().is_ok_and(|hour| hour <= 14)
        && zone_valid
}

fn decode_windows_1252(bytes: &[u8]) -> String {
    const C1: [char; 32] = [
        '€', '\u{0081}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{008d}', 'Ž', '\u{008f}',
        '\u{0090}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{009d}', 'ž', 'Ÿ',
    ];
    bytes
        .iter()
        .map(|byte| match byte {
            0x80..=0x9f => C1[(byte - 0x80) as usize],
            _ => char::from(*byte),
        })
        .collect()
}

fn decode_entities(value: &str) -> Result<String, StatementParseError> {
    let mut decoded = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('&') {
        decoded.push_str(&rest[..start]);
        let entity_tail = &rest[start + 1..];
        let end = entity_tail.find(';').ok_or(StatementParseError)?;
        let entity = &entity_tail[..end];
        let character = match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            numeric if numeric.starts_with("#x") || numeric.starts_with("#X") => {
                char::from_u32(u32::from_str_radix(&numeric[2..], 16).map_err(|_| StatementParseError)?)
                    .filter(|ch| *ch != '\0')
                    .ok_or(StatementParseError)?
            }
            numeric if numeric.starts_with('#') => {
                char::from_u32(numeric[1..].parse::<u32>().map_err(|_| StatementParseError)?)
                    .filter(|ch| *ch != '\0')
                    .ok_or(StatementParseError)?
            }
            _ => return Err(StatementParseError),
        };
        decoded.push(character);
        rest = &entity_tail[end + 1..];
    }
    decoded.push_str(rest);
    Ok(decoded)
}

fn count_aggregate_tags(upper: &str, name: &str) -> usize {
    let mut count = 0;
    let mut offset = 0;
    let open = format!("<{name}");
    while let Some(relative) = upper[offset..].find(&open) {
        let start = offset + relative;
        let boundary = upper.as_bytes().get(start + open.len()).copied();
        if boundary.is_some_and(|byte| byte == b'>' || byte.is_ascii_whitespace()) {
            count += 1;
        }
        offset = start + open.len();
    }
    count
}

fn has_aggregate_close(upper: &str, name: &str) -> bool {
    upper.contains(&format!("</{name}>"))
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
            let digits = bank_id
                .chars()
                .filter(|character| character.is_ascii_digit())
                .collect::<String>();
            if digits.len() < 4
                || digits
                    .chars()
                    .rev()
                    .take(4)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect::<String>()
                    != *last4
            {
                return Err(invalid(
                    "statement",
                    "A conta informada no arquivo não corresponde à conta selecionada.",
                ));
            }
        }
        let import_id = tx
            .query(
                "INSERT INTO bank_statement_imports (firm_id, account_id, period_from, period_to,
                 file_kind, line_count, closing_balance_cents, closing_balance_date, created_by)
                 VALUES ($1, $2, $3::date, $4::date, $5, $6, $7, $8::date, $9) RETURNING id",
            )
            .bind(firm_id)
            .bind(account_id)
            .bind(&parsed.period_from)
            .bind(&parsed.period_to)
            .bind(parsed.file_kind)
            .bind(line_count as i32)
            .bind(parsed.closing_balance_cents)
            .bind(parsed.closing_balance_date.as_deref())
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
    Ok(
        statement_lines_page(firm_id, account_id, status, "0001-01", "9999-12", 1)
            .await?
            .lines,
    )
}

pub async fn statement_lines_page(
    firm_id: i64,
    account_id: i64,
    status: &str,
    from: &str,
    until: &str,
    page: i64,
) -> laravel::Result<StatementLinePage> {
    const PAGE_SIZE: i64 = 100;
    let requested_page = page.max(1);
    let count = db::query!(
        "SELECT count(*) FROM bank_statement_lines WHERE firm_id = {firm_id} AND account_id = {account_id}
        AND status = {status} AND posted_on >= (({from} || '-01')::date)
        AND posted_on < (({until} || '-01')::date + INTERVAL '1 month')"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    let last_page = (count + PAGE_SIZE - 1) / PAGE_SIZE;
    let page = requested_page.min(last_page.max(1));
    let offset = (page - 1) * PAGE_SIZE;
    let rows = db::query!(
        "SELECT l.id, l.posted_on::text AS posted_on, l.amount_cents, l.memo_encrypted,
        l.status, l.ignored_reason, m.entry_id AS matched_entry_id, e.description AS matched_description,
        efl.legal_case_id AS matched_legal_case_id
        FROM bank_statement_lines l
        LEFT JOIN bank_reconciliation_matches m ON m.firm_id = l.firm_id AND m.line_id = l.id AND m.unmatched_at IS NULL
        LEFT JOIN finance_entries e ON e.firm_id = m.firm_id AND e.id = m.entry_id
        LEFT JOIN finance_entry_links efl ON efl.firm_id = e.firm_id AND efl.entry_id = e.id
        WHERE l.firm_id = {firm_id} AND l.account_id = {account_id} AND l.status = {status}
        AND l.posted_on >= (({from} || '-01')::date)
        AND l.posted_on < (({until} || '-01')::date + INTERVAL '1 month')
        ORDER BY l.posted_on DESC, l.id DESC LIMIT {PAGE_SIZE} OFFSET {offset}"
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
            matched_entry_description: row.matched_description.map(|value| value.as_str().to_owned()),
            matched_entry_case_reference: None,
            matched_entry_legal_case_id: row.matched_legal_case_id,
        });
    }
    Ok(StatementLinePage {
        lines: result,
        page,
        last_page: last_page.max(1),
    })
}

async fn suggestions(firm_id: i64, line_id: i64) -> laravel::Result<Vec<Suggestion>> {
    let rows = db::query!(
        "SELECT e.id AS entry_id, e.occurred_on::text AS occurred_on, e.amount_cents::text AS amount_cents,
        e.direction, e.description, abs(e.occurred_on - l.posted_on)::integer AS date_distance, efl.legal_case_id
        FROM bank_statement_lines l JOIN finance_entries e ON e.firm_id = l.firm_id
        AND e.account_id = l.account_id AND e.amount_cents = abs(l.amount_cents)
        AND ((l.amount_cents > 0 AND e.direction = 'entrada') OR (l.amount_cents < 0 AND e.direction = 'saida'))
        AND e.occurred_on BETWEEN l.posted_on - 3 AND l.posted_on + 3
        LEFT JOIN finance_entry_links efl ON efl.firm_id = e.firm_id AND efl.entry_id = e.id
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
            legal_case_id: row.legal_case_id,
            case_reference: None,
        })
        .collect())
}

pub async fn reconciliation_entry(firm_id: i64, entry_id: i64) -> laravel::Result<Option<ReconciliationEntry>> {
    let row = db::query!(
        "SELECT e.id, e.account_id, e.category_id, e.amount_cents::text AS amount_cents, e.direction,
        e.occurred_on::text AS occurred_on, e.description, e.reverses_entry_id, efl.legal_case_id
        FROM finance_entries e LEFT JOIN finance_entry_links efl ON efl.firm_id = e.firm_id AND efl.entry_id = e.id
        WHERE e.firm_id = {firm_id} AND e.id = {entry_id}"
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
        legal_case_id: row.legal_case_id,
        case_reference: None,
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
    legal_case_id: Option<i64>,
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
        finance::ensure_manual_entry_category_allowed(tx, firm_id, category_id).await?;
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
            SELECT closing_balance_cents::text AS cents, closing_balance_date::text AS balance_date FROM bank_statement_imports WHERE firm_id = {firm_id}
                AND account_id = {account_id} AND closing_balance_cents IS NOT NULL
                AND closing_balance_date >= (({from} || '-01')::date)
                AND closing_balance_date < (({until} || '-01')::date + INTERVAL '1 month')
            ORDER BY closing_balance_date DESC, id DESC LIMIT 1
        ), statement_ledger AS (
            SELECT (a.opening + COALESCE(SUM(CASE e.direction WHEN 'entrada' THEN e.amount_cents ELSE -e.amount_cents END), 0))::text AS cents
            FROM account a LEFT JOIN statement s ON TRUE LEFT JOIN finance_entries e ON e.firm_id = {firm_id}
                AND e.account_id = {account_id} AND e.occurred_on <= s.balance_date::date
            GROUP BY a.opening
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
        SELECT balance.cents AS ledger_balance_cents,
            CASE WHEN statement.cents IS NULL THEN NULL ELSE statement_ledger.cents END AS statement_ledger_balance_cents,
            statement.cents AS statement_balance_cents, statement.balance_date AS statement_balance_date,
            CASE WHEN statement.cents IS NULL THEN NULL ELSE (statement.cents::numeric - statement_ledger.cents::numeric)::text END AS difference_cents,
            counts.pending AS pending_count, counts.reconciled AS reconciled_count, counts.ignored AS ignored_count,
            unmatched.amount AS unmatched_entry_count
        FROM balance CROSS JOIN counts CROSS JOIN unmatched LEFT JOIN statement ON TRUE
        CROSS JOIN statement_ledger"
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
