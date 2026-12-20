//! Written-out pt-BR number and statutory Roman-numeral extraction (#220).

use std::sync::OnceLock;

use regex::Regex;

use super::ExtractedToken;
use super::extract::mask_spans;

const NUM_WORD: &str = r"(?:um|uma|dois|duas|tr[êe]s|quatro|cinco|seis|sete|oito|nove|dez|onze|doze|treze|catorze|quatorze|quinze|dezesseis|dezessete|dezoito|dezenove|vinte|trinta|quarenta|cinquenta|sessenta|setenta|oitenta|noventa|cem|cento|duzent[oa]s|trezent[oa]s|quatrocent[oa]s|quinhent[oa]s|seiscent[oa]s|setecent[oa]s|oitocent[oa]s|novecent[oa]s|mil|milh[ãa]o|milh[õo]es|bilh[ãa]o|bilh[õo]es|primeir[oa]|segund[oa]|terceir[oa]|quart[oa]|quint[oa]|sext[oa]|s[ée]tim[oa]|oitav[oa]|non[oa]|d[ée]cim[oa]|vig[ée]sim[oa]|trig[ée]sim[oa])";

const UNIT_WORD: &str = r"(?:dias?|meses|m[êe]s|anos?|horas?|minutos?|reais|real|por\s+cento|parcelas?|vezes|artigos?|par[áa]grafos?|incisos?)";

fn written_with_unit_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let pat = format!(r"(?i)\b({NUM_WORD}(?:\s+(?:e\s+)?{NUM_WORD})*)\s+{UNIT_WORD}\b");
        Regex::new(&pat).expect("written with unit regex")
    })
}

fn legal_ordinal_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(artigo|par[áa]grafo|inciso)\s+(primeir[oa]|segund[oa]|terceir[oa]|quart[oa]|quint[oa]|sext[oa]|s[ée]tim[oa]|oitav[oa]|non[oa]|d[ée]cim[oa]|[úu]nico)\b",
        )
        .expect("legal ordinal regex")
    })
}

fn compound_written_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let pat = format!(r"(?i)\b{NUM_WORD}(?:\s+(?:e\s+)?{NUM_WORD})+\b");
        Regex::new(&pat).expect("compound written regex")
    })
}

fn roman_statutory_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(incisos?|cap[íi]tulos?|t[íi]tulos?|se[çc][õo]es|se[çc][ãa]o|livros?|anexos?)\s+([IVXLCDM]+(?:\s*(?:,|e)\s*[IVXLCDM]+)*)\b")
            .expect("roman statutory regex")
    })
}

fn strict_roman_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^M{0,3}(CM|CD|D?C{0,3})(XC|XL|L?X{0,3})(IX|IV|V?I{0,3})$").expect("strict roman regex")
    })
}

pub(super) fn extract_written_and_roman(work: &mut String, out: &mut Vec<ExtractedToken>) {
    extract_roman_statutory(work, out);
    extract_written_matches(work, written_with_unit_re(), "written", out);
    extract_written_matches(work, legal_ordinal_re(), "written", out);
    extract_written_matches(work, compound_written_re(), "written", out);
}

fn extract_written_matches(work: &mut String, re: &Regex, prefix: &str, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for m in re.find_iter(work) {
        let norm = normalize_pt_phrase(m.as_str());
        out.push(ExtractedToken {
            canonical: format!("{prefix}:{norm}"),
            display: m.as_str().to_string(),
        });
        spans.push((m.start(), m.end()));
    }
    mask_spans(work, &spans);
}

fn extract_roman_statutory(work: &mut String, out: &mut Vec<ExtractedToken>) {
    let mut spans = Vec::new();
    for cap in roman_statutory_re().captures_iter(work) {
        let Some(full) = cap.get(0) else { continue };
        let kind = normalize_roman_kind(&cap[1]);
        let numerals: Vec<String> = cap[2]
            .split(|c: char| !c.is_ascii_alphabetic())
            .filter(|part| !part.is_empty() && !part.eq_ignore_ascii_case("e"))
            .map(str::to_uppercase)
            .filter(|r| is_valid_roman(r))
            .collect();
        if numerals.is_empty() {
            continue;
        }
        for roman in numerals {
            out.push(ExtractedToken {
                canonical: format!("roman:{kind}:{roman}"),
                display: full.as_str().to_string(),
            });
        }
        spans.push((full.start(), full.end()));
    }
    mask_spans(work, &spans);
}

fn is_valid_roman(s: &str) -> bool {
    !s.is_empty() && strict_roman_re().is_match(s)
}

fn normalize_roman_kind(raw: &str) -> &'static str {
    let lower = normalize_pt_phrase(raw);
    if lower.starts_with("inciso") {
        "inciso"
    } else if lower.starts_with("capitulo") {
        "capitulo"
    } else if lower.starts_with("titulo") {
        "titulo"
    } else if lower.starts_with("secao") || lower.starts_with("secoes") {
        "secao"
    } else if lower.starts_with("livro") {
        "livro"
    } else {
        "anexo"
    }
}

fn normalize_pt_phrase(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ã' | 'â' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            _ => c,
        })
        .collect()
}
