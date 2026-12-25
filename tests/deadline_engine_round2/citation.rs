use super::support::{procedural, tjsp, warning};
use crate::common::dates::d;
use app::support::deadlines::{NationalCalendar, RULE_VERSION, StepKind, TriggerKind, calculate};

#[test]
fn rule_version_is_bumped_for_round_two() {
    assert_eq!(RULE_VERSION, "2026-12-25.3");
}

// ---------------------------------------------------------------------------------------------------------------
// I5: CPC Art. 231 IX; Res. CNJ 455/2022 Art. 20 §3º-B ("começa a correr no quinto dia útil seguinte à confirmação").
// ---------------------------------------------------------------------------------------------------------------
#[test]
fn electronic_citation_gemini_example_one() {
    // Confirmed Mon 08/03/2027, 15 days at the TJSP. Business days after it: Tue 09 (1), Wed 10 (2), Thu 11 (3),
    // Fri 12 (4), Mon 15/03 (5) = first counted day.
    // Counting: 15 (1), 16 (2), 17 (3), 18 (4), 19 (5), 22 (6), 23 (7), 24 (8); Thu 25/03 (Quinta-feira Santa, no
    // court business) and Fri 26/03 (Sexta-feira da Paixão) skipped; 29 (9), 30 (10), 31 (11), 01/04 (12), 02 (13),
    // 05 (14), Tue 06/04/2027 (15).
    // Gemini's example says Mon 05/04/2027: it skips 26/03 but not the TJSP's Quinta-feira Santa (25/03). Reported.
    let request = procedural(TriggerKind::ElectronicCitationConfirmed, "2027-03-08", 15, "8.26");
    let result = tjsp(false).calculate(&request).unwrap();
    assert_eq!(result.start_date, d("2027-03-12"));
    assert_eq!(result.fatal_date, d("2027-04-06"), "{:#?}", result.trail);
    assert!(warning(&result, "electronic_citation_reading").contains("15/03/2027"));
    assert!(warning(&result, "electronic_citation_reading").contains("leitura literal"));
    assert!(!result.has_warning("electronic_citation_fifth_day_suspended"));

    // National calendar only (no Quinta-feira Santa): … 24 (8), 25 (9), 26 (10), 29 (11), 30 (12), 31 (13),
    // 01/04 (14), Fri 02/04/2027 (15).
    let national = calculate(&request, &NationalCalendar).unwrap();
    assert_eq!(national.fatal_date, d("2027-04-02"));
}

#[test]
fn electronic_citation_gemini_example_two_in_the_city_of_sao_paulo() {
    // Confirmed Mon 14/12/2026, 15 days, City of São Paulo. Business days after it: Tue 15 (1), Wed 16 (2), Thu 17 (3),
    // Fri 18 (4). The TJSP recess (20/12–06/01, RITJSP Art. 116 §2º) has no court business, so the 5th business day is
    // Thu 07/01/2027, inside the Art. 220 suspension (20/12–20/01): counting starts on the first business day after
    // it, Thu 21/01/2027 (the same first counted day as Gemini's, who took 21/12 as the 5th).
    // Counting: 21 (1), 22 (2); Mon 25/01 (São Paulo's anniversary) skipped; 26 (3), 27 (4), 28 (5), 29 (6),
    // 01/02 (7), 02 (8), 03 (9), 04 (10), 05 (11); Mon 08 and Tue 09/02 (Carnaval, no court business) skipped;
    // Wed 10/02 (12; reduced hours count mid-period, Art. 224 §1º), 11 (13), 12 (14), Mon 15/02/2027 (15).
    // Gemini's example says Thu 11/02/2027: it does not skip the TJSP's Carnaval. Reported.
    let request = procedural(TriggerKind::ElectronicCitationConfirmed, "2026-12-14", 15, "8.26/1");
    let result = tjsp(true).calculate(&request).unwrap();
    assert_eq!(result.fatal_date, d("2027-02-15"), "{:#?}", result.trail);
    let first_counted = result.trail.iter().find(|s| s.kind == StepKind::Counted).unwrap();
    assert_eq!(first_counted.date, d("2027-01-21"));
    let message = warning(&result, "electronic_citation_fifth_day_suspended");
    assert!(message.contains("07/01/2027"), "{message}");
    assert!(message.contains("21/01/2027"), "{message}");
}

#[test]
fn electronic_citation_fourth_business_day_is_never_protracted() {
    // #103, I5 (rule 2026-12-04.3). Confirmed Tue 02/02/2027 at the TJSP. Business days: Wed 03 (1), Thu 04 (2),
    // Fri 05 (3); Mon 08 and Tue 09 (Carnaval) skipped; Wed 10/02 (4, reduced hours). The 5th, Thu 11/02, is the first
    // counted day: 11 (1), 12 (2), 15 (3), 16 (4), Wed 17/02/2027 (5).
    // Before this rule the reduced hours protracted the 4th day to Thu 11/02 (Art. 224 §1º) and the fatal date was
    // Thu 18/02/2027, one business day later.
    let result = tjsp(false)
        .calculate(&procedural(
            TriggerKind::ElectronicCitationConfirmed,
            "2027-02-02",
            5,
            "8.26",
        ))
        .unwrap();
    assert_eq!(result.start_date, d("2027-02-10"));
    assert_eq!(result.fatal_date, d("2027-02-17"), "{:#?}", result.trail);
    assert!(!result.trail.iter().any(|s| s.kind == StepKind::Postponed));
}

// ---------------------------------------------------------------------------------------------------------------
// I8: Art. 224 §1º CPC, reduced hours on the end day.
// ---------------------------------------------------------------------------------------------------------------
#[test]
fn reduced_hours_on_the_end_day_recommend_the_original_date() {
    // Published Wed 03/02/2027 at the TJSP, 3 business days: Thu 04 (1), Fri 05 (2); Mon 08 and Tue 09 (Carnaval)
    // skipped; Wed 10/02 (3) has reduced hours (from 13h) → end day protracted to Thu 11/02/2027 (Art. 224 §1º).
    let result = tjsp(false)
        .calculate(&procedural(TriggerKind::Publication, "2027-02-03", 3, "8.26"))
        .unwrap();
    assert_eq!(result.fatal_date, d("2027-02-11"));
    let message = warning(&result, "end_postponed_partial_hours");
    assert!(message.contains("Vencimento adiado por expediente reduzido (art. 224, § 1º, CPC)"));
    assert!(message.contains("Em autos eletrônicos, recomenda-se protocolar até a data original (10/02/2027)"));

    // An end day moved by a holiday (not reduced hours) has no such warning: published Mon 22/03/2027, 3 days: Tue 23
    // (1), Wed 24 (2); 25 and 26 skipped; Mon 29/03 (3).
    let holiday = tjsp(false)
        .calculate(&procedural(TriggerKind::Publication, "2027-03-22", 3, "8.26"))
        .unwrap();
    assert_eq!(holiday.fatal_date, d("2027-03-29"));
    assert!(!holiday.has_warning("end_postponed_partial_hours"));
}
