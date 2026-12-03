//! Mapping between a court's CNJ `J.TR` code (Res. CNJ 65/2008) and the tribunal acronym DJEN uses
//! (`siglaTribunal`, and `sigla` in `GET /api/v1/comunicacao/tribunal`).
//!
//! Res. CNJ 65/2008 numbers state courts (J = 8), electoral courts (J = 6) and state military courts (J = 9) by the
//! alphabetical order of the state's name (01 AC … 26 SP, 27 TO), regional federal courts (J = 4) and labour courts
//! (J = 5) by region, and superior courts with TR = 00. The official text was not reachable on 2026-12-03 (403 from
//! atos.cnj.jus.br); the table was checked against live DJEN data instead (the CNJ numbers of TJAC, TJAP, TJAM,
//! TJDFT, TJMT, TJMS, TJRO, TJRR, TJTO, TJMMG, TJMRS, TRE-AC, TRE-SP and TRT14 communications). TODO(legal): confirm
//! against the resolution's text.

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
