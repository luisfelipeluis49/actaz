//! The `data;descricao;valor` statement. A refused file says which lines and why, without repeating what is in them.

use std::collections::HashMap;

use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

use super::ofx::{decode_entities, parse_pt_date};
use super::{MAX_STATEMENT_LINES, StatementLine};
use crate::services::finance;

const HEADER: &str = "data;descricao;valor";

/// How many faults the message lists; the others are only counted.
const LISTED_FAULTS: usize = 10;

/// Why a CSV statement was refused. Lines are numbered as an editor shows them.
#[derive(Debug, Default)]
pub struct CsvFaults {
    listed: Vec<String>,
    total: usize,
}

impl CsvFaults {
    /// A fault of one line of the file.
    pub(super) fn at(line: usize, why: impl AsRef<str>) -> Self {
        let mut faults = Self::default();
        faults.add(line, why.as_ref());
        faults
    }

    fn add(&mut self, line: usize, why: &str) {
        self.total += 1;
        if self.listed.len() < LISTED_FAULTS {
            self.listed.push(format!("Linha {line}: {why}."));
        }
    }

    /// The whole answer, one line of text for each fault.
    pub fn message(&self) -> String {
        let summary = match self.total {
            0 | 1 => "Nada foi importado.".to_owned(),
            total if total > LISTED_FAULTS => {
                format!("Nada foi importado: {total} linhas com problema. As {LISTED_FAULTS} primeiras:")
            }
            total => format!("Nada foi importado: {total} linhas com problema."),
        };
        std::iter::once(summary)
            .chain(self.listed.iter().cloned())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Reads every line before answering, so that one upload shows all that has to be fixed. `first_line` is the number
/// of the header line: blank lines before it were trimmed.
pub(super) fn parse_csv(text: &str, first_line: usize) -> Result<Vec<StatementLine>, CsvFaults> {
    let mut rows = text.lines();
    check_header(rows.next().unwrap_or_default()).map_err(|why| CsvFaults::at(first_line, why))?;
    let mut lines = Vec::new();
    let mut occurrences = HashMap::new();
    let mut faults = CsvFaults::default();
    let mut read = 0;
    for (number, row) in (first_line + 1..).zip(rows) {
        read += 1;
        if read > MAX_STATEMENT_LINES {
            let why = format!("o arquivo passa de {MAX_STATEMENT_LINES} lançamentos; divida o período");
            return Err(CsvFaults::at(number, why));
        }
        match parse_row(row, &mut occurrences) {
            Ok(line) => lines.push(line),
            Err(why) => faults.add(number, &why),
        }
    }
    if read == 0 {
        return Err(CsvFaults::at(first_line, "só há o cabeçalho, sem nenhum lançamento"));
    }
    if faults.total > 0 {
        return Err(faults);
    }
    Ok(lines)
}

fn check_header(header: &str) -> Result<(), String> {
    if header == HEADER {
        return Ok(());
    }
    if !header.contains(';') && header.contains([',', '\t', '|']) {
        return Err(format!(
            "as colunas devem ser separadas por ponto e vírgula (;). O cabeçalho é {HEADER}"
        ));
    }
    let found = header
        .split(';')
        .map(|name| name.trim().trim_matches('"').to_lowercase())
        .collect::<Vec<_>>();
    let missing = HEADER
        .split(';')
        .filter(|name| !found.iter().any(|other| other == name))
        .collect::<Vec<_>>();
    if missing.is_empty() {
        return Err(format!(
            "o cabeçalho deve ser exatamente {HEADER}, em minúsculas e sem outras colunas"
        ));
    }
    Err(format!(
        "faltam colunas no cabeçalho ({}). Ele deve ser {HEADER}",
        missing.join(", ")
    ))
}

type Occurrences = HashMap<(String, i64, String), usize>;

/// Parses one row. Repeated identical rows get distinct ids via their occurrence index.
fn parse_row(row: &str, occurrences: &mut Occurrences) -> Result<StatementLine, String> {
    if row.trim().is_empty() {
        return Err("linha em branco".to_owned());
    }
    let fields = split_fields(row)?;
    let [date, description, amount] = fields.as_slice() else {
        return Err(format!(
            "há {} colunas, e são 3 ({HEADER}), separadas por ponto e vírgula",
            fields.len()
        ));
    };
    let posted_on = parse_pt_date(date).ok_or("data inválida; use dd/mm/aaaa")?;
    let amount_cents = parse_amount(amount)?;
    let description = normalized(description);
    let key = (posted_on.clone(), amount_cents, description);
    let occurrence = occurrences.entry(key.clone()).or_default();
    let bank_txn_id = format!("csv:{}", fingerprint(&key, *occurrence));
    *occurrence += 1;
    Ok(StatementLine {
        posted_on,
        amount_cents,
        bank_txn_id,
        memo: key.2.chars().take(255).collect(),
    })
}

/// A lone `&`, as in a firm's name, stays as it is; entity codes are decoded.
fn normalized(description: &str) -> String {
    decode_entities(description)
        .unwrap_or_else(|_| description.to_owned())
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .nfc()
        .collect()
}

fn parse_amount(value: &str) -> Result<i64, &'static str> {
    let magnitude = value.strip_prefix(['-', '+']).unwrap_or(value);
    let cents = finance::parse_brl_cents(magnitude).ok_or("valor inválido; use reais com vírgula, como -1.234,56")?;
    if cents == 0 {
        return Err("o valor é zero");
    }
    Ok(if value.starts_with('-') { -cents } else { cents })
}

fn fingerprint(key: &(String, i64, String), occurrence: usize) -> String {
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

/// Semicolon fields; a field in quotes may hold a semicolon and doubled quotes.
fn split_fields(row: &str) -> Result<Vec<String>, &'static str> {
    const BAD_QUOTES: &str = "aspas sem fechar ou fora do lugar";
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut chars = row.chars().peekable();
    let mut quoted = false;
    let mut closed_quote = false;
    while let Some(ch) = chars.next() {
        if quoted {
            if ch != '"' {
                field.push(ch);
            } else if chars.next_if_eq(&'"').is_some() {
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
            return Err(BAD_QUOTES);
        } else {
            field.push(ch);
        }
    }
    if quoted {
        return Err(BAD_QUOTES);
    }
    fields.push(field);
    Ok(fields)
}
