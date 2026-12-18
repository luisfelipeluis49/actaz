use std::collections::HashMap;

use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

use super::ofx::{
    count_aggregate_tags, decode_entities, decode_windows_1252, extract_blocks, find_block, has_aggregate_close,
    parse_ofx_date, parse_pt_date, tag_value,
};
use super::{MAX_FILE_BYTES, MAX_STATEMENT_LINES, ParsedStatement, StatementLine, StatementParseError};
use crate::services::finance;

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
    let statement_block = ofx_statement_block(text, &upper)?;
    let currency = ofx_currency(text)?;
    if file_kind == "ofx_sgml" && !upper.starts_with("OFXHEADER:") {
        return Err(StatementParseError);
    }
    let bank_account_id = ofx_bank_account_id(text)?;
    let lines = ofx_statement_lines(statement_block)?;
    let ledger = find_block(text, "LEDGERBAL");
    let (closing_balance_cents, closing_balance_date) = ofx_closing_balance(ledger)?;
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

/// Returns the single checking or credit-card statement block; exactly one must be present.
fn ofx_statement_block<'a>(text: &'a str, upper: &str) -> Result<&'a str, StatementParseError> {
    let statement_count = count_aggregate_tags(upper, "STMTRS") + count_aggregate_tags(upper, "CCSTMTRS");
    if statement_count != 1 {
        return Err(StatementParseError);
    }
    let tag = if count_aggregate_tags(upper, "STMTRS") == 1 {
        "STMTRS"
    } else {
        "CCSTMTRS"
    };
    find_block(text, tag).ok_or(StatementParseError)
}

fn ofx_bank_account_id(text: &str) -> Result<Option<String>, StatementParseError> {
    find_block(text, "BANKACCTFROM")
        .or_else(|| find_block(text, "CCACCTFROM"))
        .and_then(|block| tag_value(block, "ACCTID"))
        .map(|value| decode_entities(&value))
        .transpose()
}

fn ofx_currency(text: &str) -> Result<String, StatementParseError> {
    let currency = tag_value(text, "CURDEF")
        .map(|value| decode_entities(&value))
        .transpose()?
        .unwrap_or_else(|| "BRL".to_owned());
    if !currency.eq_ignore_ascii_case("BRL") {
        return Err(StatementParseError);
    }
    Ok(currency)
}

fn ofx_statement_lines(statement_block: &str) -> Result<Vec<StatementLine>, StatementParseError> {
    let list_blocks = extract_blocks(statement_block, "BANKTRANLIST")?;
    let blocks = list_blocks
        .iter()
        .flat_map(|block| extract_blocks(block, "STMTTRN").unwrap_or_default())
        .collect::<Vec<_>>();
    if blocks.is_empty() || blocks.len() > MAX_STATEMENT_LINES {
        return Err(StatementParseError);
    }
    blocks.iter().map(|block| parse_ofx_transaction(block)).collect()
}

fn parse_ofx_transaction(block: &str) -> Result<StatementLine, StatementParseError> {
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
    Ok(StatementLine {
        posted_on,
        amount_cents,
        bank_txn_id,
        memo: truncate_chars(memo.trim(), 255),
    })
}

/// Reads the ledger balance and its as-of date; a ledger block with either value missing or malformed is rejected.
fn ofx_closing_balance(ledger: Option<&str>) -> Result<(Option<i64>, Option<String>), StatementParseError> {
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
    Ok((closing_balance_cents, closing_balance_date))
}

fn parse_csv(text: &str) -> Result<ParsedStatement, StatementParseError> {
    let mut rows = text.lines();
    if rows.next().ok_or(StatementParseError)? != "data;descricao;valor" {
        return Err(StatementParseError);
    }
    let mut lines = Vec::new();
    let mut occurrences = HashMap::<(String, i64, String), usize>::new();
    for row in rows {
        if row.is_empty() || lines.len() >= MAX_STATEMENT_LINES {
            return Err(StatementParseError);
        }
        lines.push(parse_csv_row(row, &mut occurrences)?);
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

/// Parses one `data;descricao;valor` row. Repeated identical rows get distinct ids via their occurrence index.
fn parse_csv_row(
    row: &str,
    occurrences: &mut HashMap<(String, i64, String), usize>,
) -> Result<StatementLine, StatementParseError> {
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
    let key = (posted_on.clone(), amount_cents, normalized_description);
    let occurrence = occurrences.entry(key.clone()).or_default();
    let bank_txn_id = format!("csv:{}", csv_fingerprint(&key, *occurrence));
    *occurrence += 1;
    Ok(StatementLine {
        posted_on,
        amount_cents,
        bank_txn_id,
        memo: description,
    })
}

fn csv_fingerprint(key: &(String, i64, String), occurrence: usize) -> String {
    let mut hash = Sha256::new();
    hash.update(key.0.as_bytes());
    hash.update([0]);
    hash.update(key.1.to_be_bytes());
    hash.update([0]);
    hash.update(key.2.as_bytes());
    hash.update([0]);
    hash.update((occurrence as u64).to_be_bytes());
    hex::encode(hash.finalize())
}

fn parse_semicolon_row(row: &str) -> Result<Vec<String>, StatementParseError> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut chars = row.chars().peekable();
    let mut quoted = false;
    let mut closed_quote = false;
    while let Some(ch) = chars.next() {
        if quoted {
            if ch != '"' {
                field.push(ch);
            } else if chars.peek() == Some(&'"') {
                chars.next();
                field.push('"');
            } else {
                quoted = false;
                closed_quote = true;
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

fn truncate_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}
