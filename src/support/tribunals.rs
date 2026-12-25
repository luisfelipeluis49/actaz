//! Mapping between a court's CNJ `J.TR` code (Res. CNJ 65/2008) and the tribunal acronym DJEN uses
//! (`siglaTribunal`, and `sigla` in `GET /api/v1/comunicacao/tribunal`).
//!
//! Res. CNJ 65/2008 (Art. 1º §5º; compiled text with Res. 223/2016 and 477/2022, Anexos IV, VI and VII,
//! atos.cnj.jus.br, checked 2026-12-03) numbers state courts (J = 8) and electoral courts (J = 6) 01 to 27 by the
//! alphabetical order of the state's name, the Federal District included (01 AC … 25 SE, 26 SP, 27 TO), and the
//! state military courts (J = 9) of MG, RS and SP as 13, 21 and 26. Regional federal courts (J = 4) and labour courts
//! (J = 5) are numbered by region, and superior courts use TR = 00. The acronyms were also checked against live DJEN
//! data (TJAC, TJAP, TJAM, TJDFT, TJMT, TJMS, TJRO, TJRR, TJTO, TJMMG, TJMRS, TRE-AC, TRE-SP and TRT14).

use crate::support::deadlines::CourtRef;

/// States in the order Res. CNJ 65/2008 numbers them (TR = position + 1).
const STATES: [&str; 27] = [
    "AC", "AL", "AP", "AM", "BA", "CE", "DF", "ES", "GO", "MA", "MT", "MS", "MG", "PA", "PB", "PR", "PE", "PI", "RJ",
    "RN", "RS", "RO", "RR", "SC", "SE", "SP", "TO",
];

/// The DJEN acronym of the court, when it is one DJEN can list.
pub fn djen_acronym(court: &CourtRef) -> Option<String> {
    let (segment, tribunal) = (court.segment?, court.tribunal?);
    let state = || STATES.get(usize::from(tribunal).checked_sub(1)?).copied();

    Some(match (segment, tribunal) {
        (3, 0) => "STJ".to_string(),
        (5, 0) => "TST".to_string(),
        (6, 0) => "TSE".to_string(),
        (7, 0) => "STM".to_string(),
        (4, 1..=6) => format!("TRF{tribunal}"),
        (5, 1..=24) => format!("TRT{tribunal}"),
        (6, _) => format!("TRE-{}", state()?),
        (8, 7) => "TJDFT".to_string(),
        (8, _) => format!("TJ{}", state()?),
        (9, 13 | 21 | 26) => format!("TJM{}", state()?),
        _ => return None,
    })
}

/// The court that published an act. A superior court is named by its acronym: a case keeps the CNJ number of the
/// tribunal it came from (Res. CNJ 65/2008), whose local holidays do not count there (#519).
pub fn publishing_court(acronym: &str, case_number: Option<&str>) -> CourtRef {
    let superior = match acronym.trim() {
        "STJ" => Some("3.00"),
        "TST" => Some("5.00"),
        "TSE" => Some("6.00"),
        "STM" => Some("7.00"),
        _ => None,
    };
    superior.or(case_number).and_then(CourtRef::parse).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acronym(code: &str) -> Option<String> {
        djen_acronym(&CourtRef::parse(code).expect("valid J.TR"))
    }

    #[test]
    fn maps_state_courts_by_alphabetical_state_order() {
        assert_eq!(acronym("8.01").as_deref(), Some("TJAC"));
        assert_eq!(acronym("8.03").as_deref(), Some("TJAP"));
        assert_eq!(acronym("8.04").as_deref(), Some("TJAM"));
        assert_eq!(acronym("8.07").as_deref(), Some("TJDFT"));
        assert_eq!(acronym("8.26").as_deref(), Some("TJSP"));
        assert_eq!(acronym("8.27").as_deref(), Some("TJTO"));
        assert_eq!(acronym("8.28"), None);
    }

    #[test]
    fn a_superior_court_wins_over_the_number_of_the_case() {
        let number = Some("0001234-03.2026.8.26.0100");
        for (named, code) in [("STJ", "3.00"), ("TST", "5.00"), ("TSE", "6.00"), ("STM", "7.00")] {
            assert_eq!(publishing_court(named, number), CourtRef::parse(code).expect("J.TR"));
            assert_eq!(acronym(code).as_deref(), Some(named));
        }
        assert_eq!(publishing_court("TJSP", number).code().as_deref(), Some("8.26"));
        assert_eq!(publishing_court("TJSP", None), CourtRef::default());
    }

    #[test]
    fn maps_federal_labour_electoral_military_and_superior_courts() {
        assert_eq!(acronym("4.03").as_deref(), Some("TRF3"));
        assert_eq!(acronym("4.07"), None);
        assert_eq!(acronym("5.02").as_deref(), Some("TRT2"));
        assert_eq!(acronym("5.14").as_deref(), Some("TRT14"));
        assert_eq!(acronym("5.00").as_deref(), Some("TST"));
        assert_eq!(acronym("6.26").as_deref(), Some("TRE-SP"));
        assert_eq!(acronym("6.00").as_deref(), Some("TSE"));
        assert_eq!(acronym("9.13").as_deref(), Some("TJMMG"));
        assert_eq!(acronym("9.21").as_deref(), Some("TJMRS"));
        assert_eq!(acronym("9.26").as_deref(), Some("TJMSP"));
        assert_eq!(acronym("9.01"), None);
        assert_eq!(acronym("3.00").as_deref(), Some("STJ"));
        // STF (J = 1) is outside DJEN (Res. CNJ 455/2022, Art. 27).
        assert_eq!(acronym("1.00"), None);
    }
}
