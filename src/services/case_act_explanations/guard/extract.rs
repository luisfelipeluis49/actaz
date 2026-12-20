//! Structured numeric, date, currency, percentage, time, and statutory token extraction (#220).

use std::sync::OnceLock;

use regex::Regex;

use super::written::extract_written_and_roman;
use super::{ExtractedToken, is_valid_ymd};

fn cnj_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b[0-9]{7}-[0-9]{2}\.[0-9]{4}\.[0-9]\.[0-9]{2}\.[0-9]{4}\b").expect("cnj regex"))
}

fn iso_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b([0-9]{4})-([0-9]{2})-([0-9]{2})\b").expect("iso date regex"))
}

fn br_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b([0-9]{1,2})/([0-9]{1,2})/([0-9]{2,4})\b").expect("br date regex"))
}

fn pt_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b([0-9]{1,2})\s+de\s+(janeiro|fevereiro|mar[çc]o|abril|maio|junho|julho|agosto|setembro|outubro|novembro|dezembro)\s+de\s+([0-9]{4})\b",
        )
        .expect("pt date regex")
    })
}

fn currency_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(R\$|BRL|US\$|€)\s*([0-9]+(?:[.,][0-9]+)*)").expect("currency prefix regex"))
}

fn currency_suffix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b([0-9]+(?:[.,][0-9]+)*)\s*(?:reais|real)\b").expect("currency suffix regex"))
}

fn percent_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b([0-9]+(?:[.,][0-9]+)?)\s*(?:%|por\s+cento\b)").expect("percent regex"))
}

fn article_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(?:art\.?|artigo)\s*(?:n[º°.]?\s*)?([0-9]+(?:\.[0-9]{3})*)[º°o]?").expect("article regex")
    })
}

fn paragraph_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:§§?|par[áa]grafos?)\s*(?:n[º°.]?\s*)?([0-9]+(?:[º°o]?\s*(?:,|e)\s*[0-9]+)*)[º°o]?")
            .expect("paragraph regex")
    })
}

fn law_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(lei\s+complementar|decreto-lei|medida\s+provis[óo]ria|emenda\s+constitucional|resolu[çc][ãa]o|provimento|enunciado|portaria|decreto|tema|lei|lc|ec|mp)\s*(?:n[º°.]?\s*)?([0-9][0-9./-]*)\b",
        )
        .expect("law regex")
    })
}

fn code_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(cf|cpc|cc|clt|cdc)\s*/\s*([0-9]{2,4})\b").expect("code regex"))
}

fn sumula_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\bs[úu]mula\s*(?:vinculante\s*)?(?:n[º°.]?\s*)?([0-9]+)\b").expect("sumula regex")
    })
}

fn time_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b([0-9]{1,2})(?:h([0-9]{2})(?:min)?\b|h\b|:([0-9]{2})(?::([0-9]{2}))?\b|\s+horas?\b)")
            .expect("time regex")
    })
}

fn number_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[0-9]+(?:[.,][0-9]+)*").expect("number regex"))
}

pub(super) fn extract_tokens(input: &str) -> Vec<ExtractedToken> {
    let mut work = input.to_string();
    let mut out = Vec::new();
    extract_non_ascii_numeric(&mut work, &mut out);
    extract_cnj(&mut work, &mut out);
    extract_dates(&mut work, &mut out);
    extract_currency_and_percent(&mut work, &mut out);
    extract_statutory(&mut work, &mut out);
    extract_times(&mut work, &mut out);
    extract_written_and_roman(&mut work, &mut out);
    extract_numbers(&work, &mut out);
    out
}

pub(super) fn mask_spans(work: &mut String, spans: &[(usize, usize)]) {
    if spans.is_empty() {
        return;
    }
    let mut bytes = std::mem::take(work).into_bytes();
    for &(start, end) in spans {
        for b in &mut bytes[start..end] {
            *b = b' ';
        }
    }
    *work = String::from_utf8(bytes).expect("spans align to utf-8 boundaries");
}

/// Fail-closed capture of any non-ASCII numeric character run (Arabic-Indic, fullwidth, superscripts, fractions).
fn extract_non_ascii_numeric(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    let mut run_start: Option<usize> = None;
    for (idx, ch) in work.char_indices() {
        let is_non_ascii_num = ch.is_numeric() && !ch.is_ascii_digit();
        if is_non_ascii_num && run_start.is_none() {
            run_start = Some(idx);
        } else if !is_non_ascii_num && let Some(start) = run_start.take() {
            push_non_ascii_token(&work[start..idx], start, idx, out, &mut spans);
        }
    }
    if let Some(start) = run_start {
        push_non_ascii_token(&work[start..], start, work.len(), out, &mut spans);
    }
    mask_spans(work, &spans);
}

fn push_non_ascii_token(
    slice: &str,
    start: usize,
    end: usize,
    out: &mut Vec<ExtractedToken>,
    spans: &mut Vec<(usize, usize)>,
) {
    out.push(ExtractedToken {
        canonical: format!("nonascii_num:{slice}"),
        display: slice.to_string(),
    });
    spans.push((start, end));
}

fn extract_cnj(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for m in cnj_re().find_iter(work) {
        let digits: String = m.as_str().chars().filter(char::is_ascii_digit).collect();
        out.push(ExtractedToken {
            canonical: format!("cnj:{digits}"),
            display: m.as_str().to_string(),
        });
        spans.push((m.start(), m.end()));
    }
    mask_spans(work, &spans);
}

fn extract_dates(work: &mut String, out: &mut Vec<ExtractedToken>) {
    extract_iso_dates(work, out);
    extract_br_dates(work, out);
    extract_pt_dates(work, out);
}

fn extract_iso_dates(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in iso_date_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let (y, m, d) = (
            cap[1].parse().unwrap_or(0),
            cap[2].parse().unwrap_or(0),
            cap[3].parse().unwrap_or(0),
        );
        if !is_valid_ymd(y, m, d) {
            continue;
        }
        out.push(ExtractedToken {
            canonical: format!("date:{y:04}-{m:02}-{d:02}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn extract_br_dates(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in br_date_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let (d, m) = (cap[1].parse().unwrap_or(0), cap[2].parse().unwrap_or(0));
        let raw_y: u32 = cap[3].parse().unwrap_or(0);
        let y = if cap[3].len() == 2 { 2000 + raw_y } else { raw_y };
        if !is_valid_ymd(y, m, d) {
            continue;
        }
        out.push(ExtractedToken {
            canonical: format!("date:{y:04}-{m:02}-{d:02}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn extract_pt_dates(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in pt_date_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let d: u32 = cap[1].parse().unwrap_or(0);
        let Some(m) = pt_month_number(&cap[2]) else { continue };
        let y: u32 = cap[3].parse().unwrap_or(0);
        if !is_valid_ymd(y, m, d) {
            continue;
        }
        out.push(ExtractedToken {
            canonical: format!("date:{y:04}-{m:02}-{d:02}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn extract_currency_and_percent(work: &mut String, out: &mut Vec<ExtractedToken>) {
    extract_currency_prefix(work, out);
    extract_currency_suffix(work, out);
    let mut pct_spans = Vec::new();
    for cap in percent_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let norm = normalize_decimal(&cap[1]);
        out.push(ExtractedToken {
            canonical: format!("pct:{norm}"),
            display: full.as_str().to_string(),
        });
        pct_spans.push((full.start(), full.end()));
    }
    mask_spans(work, &pct_spans);
}

fn extract_currency_prefix(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in currency_prefix_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let code = match cap[1].to_uppercase().as_str() {
            "US$" => "usd",
            "€" => "eur",
            _ => "brl",
        };
        let norm = normalize_decimal(&cap[2]);
        out.push(ExtractedToken {
            canonical: format!("{code}:{norm}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn extract_currency_suffix(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in currency_suffix_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let norm = normalize_decimal(&cap[1]);
        out.push(ExtractedToken {
            canonical: format!("brl:{norm}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn extract_statutory(work: &mut String, out: &mut Vec<ExtractedToken>) {
    collect_single_capture(work, article_re(), "art", out);
    collect_law_captures(work, out);
    collect_code_captures(work, out);
    collect_paragraph_captures(work, out);
    collect_single_capture(work, sumula_re(), "sumula", out);
}

fn collect_single_capture(work: &mut String, re: &Regex, prefix: &str, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in re.captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let clean: String = cap[1].chars().filter(char::is_ascii_digit).collect();
        let num = clean.trim_start_matches('0');
        let num = if num.is_empty() { "0" } else { num };
        out.push(ExtractedToken {
            canonical: format!("{prefix}:{num}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn collect_paragraph_captures(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in paragraph_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        for m in number_re().find_iter(&cap[1]) {
            let num = m.as_str().trim_start_matches('0');
            let num = if num.is_empty() { "0" } else { num };
            out.push(ExtractedToken {
                canonical: format!("par:{num}"),
                display: full.as_str().to_string(),
            });
        }
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn collect_law_captures(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in law_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let kind: String = cap[1].split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        let num: String = cap[2].chars().filter(|c| *c != '.').collect();
        out.push(ExtractedToken {
            canonical: format!("law:{kind}:{num}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn collect_code_captures(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in code_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let kind = cap[1].to_lowercase();
        let num = cap[2].to_string();
        out.push(ExtractedToken {
            canonical: format!("code:{kind}:{num}"),
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn extract_times(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in time_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let hour: u32 = cap[1].parse().unwrap_or(0);
        let min_str = cap.get(2).or_else(|| cap.get(3)).map_or("00", |m| m.as_str());
        let min: u32 = min_str.parse().unwrap_or(0);
        let sec: u32 = cap.get(4).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
        let canonical = if sec > 0 {
            format!("time:{hour:02}:{min:02}:{sec:02}")
        } else {
            format!("time:{hour:02}:{min:02}")
        };
        out.push(ExtractedToken {
            canonical,
            display: full.as_str().to_string(),
        });
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn extract_numbers(work: &str, out: &mut Vec<ExtractedToken>) {
    for m in number_re().find_iter(work) {
        let norm = normalize_decimal(m.as_str());
        out.push(ExtractedToken {
            canonical: format!("num:{norm}"),
            display: m.as_str().to_string(),
        });
    }
}

fn normalize_decimal(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches(['.', ',']);
    let (int_part, frac_part) = split_decimal(trimmed);
    let clean_int: String = int_part.chars().filter(char::is_ascii_digit).collect();
    let int_norm = clean_int.trim_start_matches('0');
    let int_norm = if int_norm.is_empty() { "0" } else { int_norm };
    match frac_part {
        Some(f) => {
            let trimmed_frac = f.trim_end_matches('0');
            if trimmed_frac.is_empty() {
                int_norm.to_string()
            } else {
                format!("{int_norm}.{trimmed_frac}")
            }
        }
        None => int_norm.to_string(),
    }
}

fn split_decimal(raw: &str) -> (&str, Option<&str>) {
    if let Some((l, r)) = raw.rsplit_once(',') {
        return (l, Some(r));
    }
    if let Some((l, r)) = raw.rsplit_once('.')
        && !(r.len() == 3 && is_valid_thousands_prefix(l))
    {
        return (l, Some(r));
    }
    (raw, None)
}

fn is_valid_thousands_prefix(left: &str) -> bool {
    let mut groups = left.split('.');
    let Some(first) = groups.next() else {
        return false;
    };
    let valid_first =
        (1..=3).contains(&first.len()) && first.bytes().all(|b| b.is_ascii_digit()) && !first.starts_with('0');
    valid_first && groups.all(|g| g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit()))
}

fn pt_month_number(name: &str) -> Option<u32> {
    match name.to_lowercase().as_str() {
        "janeiro" => Some(1),
        "fevereiro" => Some(2),
        "março" | "marco" => Some(3),
        "abril" => Some(4),
        "maio" => Some(5),
        "junho" => Some(6),
        "julho" => Some(7),
        "agosto" => Some(8),
        "setembro" => Some(9),
        "outubro" => Some(10),
        "novembro" => Some(11),
        "dezembro" => Some(12),
        _ => None,
    }
}
