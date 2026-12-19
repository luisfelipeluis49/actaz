use super::date;
use app::http::handlers::erp::finance::csv_text_cell;
use app::services::finance_collection;
use finance_collection::{EncargosMode, IndexRate, MultaBand};

#[test]
fn charges_round_components_and_handle_multa_bands() {
    assert_multa_bands();
    assert_full_term_charges();
    assert_partial_month_charges();
    assert_subcent_interest_rounds_down();
    assert_month_end_due_correction();
    assert_leap_february_correction();
    assert_half_cent_rounding();
    assert_contractual_and_negative_rates();
    assert_missing_index_error();
}

fn assert_multa_bands() {
    assert_eq!(finance_collection::multa_band(1_000), MultaBand::Allowed);
    assert_eq!(finance_collection::multa_band(1_001), MultaBand::Warning);
    assert_eq!(finance_collection::multa_band(2_000), MultaBand::Warning);
    assert_eq!(finance_collection::multa_band(2_001), MultaBand::Warning);
    assert_eq!(finance_collection::multa_band(10_000), MultaBand::Warning);
    assert_eq!(finance_collection::multa_band(10_001), MultaBand::Blocked);
}

fn assert_full_term_charges() {
    let indices = vec![
        IndexRate {
            series: "ipca".into(),
            month: date("2027-01-01"),
            rate_ppm: 12_000,
        },
        IndexRate {
            series: "ipca".into(),
            month: date("2027-02-01"),
            rate_ppm: 0,
        },
        IndexRate {
            series: "taxa_legal".into(),
            month: date("2027-01-01"),
            rate_ppm: 9_000,
        },
        IndexRate {
            series: "taxa_legal".into(),
            month: date("2027-02-01"),
            rate_ppm: 9_000,
        },
    ];
    let example = finance_collection::compute_charges(
        1_000_000,
        date("2027-01-01"),
        date("2027-03-01"),
        0,
        EncargosMode::Legal,
        None,
        &indices,
    )
    .unwrap();
    assert_eq!(example.correction_cents, 12_000);
    assert_eq!(example.interest_cents, 18_216);
    assert_eq!(example.total_cents, 1_030_216); // R$ 10.302,16
}

fn assert_partial_month_charges() {
    let partial_month = finance_collection::compute_charges(
        100_000,
        date("2027-01-01"),
        date("2027-01-16"),
        0,
        EncargosMode::Legal,
        None,
        &[
            IndexRate {
                series: "ipca".into(),
                month: date("2027-01-01"),
                rate_ppm: 31_000,
            },
            IndexRate {
                series: "taxa_legal".into(),
                month: date("2027-01-01"),
                rate_ppm: 31_000,
            },
        ],
    )
    .unwrap();
    assert_eq!(partial_month.correction_cents, 1_500);
    assert_eq!(partial_month.interest_cents, 1_523);
}

fn assert_subcent_interest_rounds_down() {
    let subcent_interest = finance_collection::compute_charges(
        100,
        date("2027-01-01"),
        date("2027-02-01"),
        0,
        EncargosMode::Legal,
        None,
        &[
            IndexRate {
                series: "ipca".into(),
                month: date("2027-01-01"),
                rate_ppm: 4_900,
            },
            IndexRate {
                series: "taxa_legal".into(),
                month: date("2027-01-01"),
                rate_ppm: 44_900,
            },
        ],
    )
    .unwrap();
    assert_eq!(subcent_interest.interest_cents, 5);
}

fn assert_month_end_due_correction() {
    let due_on_month_end = finance_collection::compute_charges(
        15_500,
        date("2027-01-31"),
        date("2027-02-01"),
        0,
        EncargosMode::Legal,
        None,
        &[
            IndexRate {
                series: "ipca".into(),
                month: date("2027-01-01"),
                rate_ppm: 1_000,
            },
            IndexRate {
                series: "ipca".into(),
                month: date("2027-02-01"),
                rate_ppm: 50_000,
            },
            IndexRate {
                series: "taxa_legal".into(),
                month: date("2027-01-01"),
                rate_ppm: 0,
            },
        ],
    )
    .unwrap();
    assert_eq!(due_on_month_end.correction_cents, 1);
}

fn assert_leap_february_correction() {
    let leap_february = finance_collection::compute_charges(
        10_000,
        date("2028-02-01"),
        date("2028-02-02"),
        0,
        EncargosMode::Legal,
        None,
        &[
            IndexRate {
                series: "ipca".into(),
                month: date("2028-02-01"),
                rate_ppm: 31_000,
            },
            IndexRate {
                series: "taxa_legal".into(),
                month: date("2028-02-01"),
                rate_ppm: 0,
            },
        ],
    )
    .unwrap();
    assert_eq!(leap_february.correction_cents, 11);
}

fn assert_half_cent_rounding() {
    let half_cent_correction = finance_collection::compute_charges(
        500,
        date("2027-01-01"),
        date("2027-02-01"),
        0,
        EncargosMode::Legal,
        None,
        &[
            IndexRate {
                series: "ipca".into(),
                month: date("2027-01-01"),
                rate_ppm: 1_000,
            },
            IndexRate {
                series: "taxa_legal".into(),
                month: date("2027-01-01"),
                rate_ppm: 0,
            },
        ],
    )
    .unwrap();
    assert_eq!(half_cent_correction.correction_cents, 1);
    let half_cent_multa = finance_collection::compute_charges(
        50,
        date("2027-01-01"),
        date("2027-02-01"),
        100,
        EncargosMode::None,
        None,
        &[],
    )
    .unwrap();
    assert_eq!(half_cent_multa.multa_cents, 1);
}

fn assert_contractual_and_negative_rates() {
    let contractual = finance_collection::compute_charges(
        100_000,
        date("2027-01-01"),
        date("2027-02-01"),
        200,
        EncargosMode::Contractual,
        Some(100),
        &[],
    )
    .unwrap();
    assert_eq!(contractual.interest_cents, 1_000);
    assert_eq!(contractual.multa_cents, 2_000);
    assert_eq!(contractual.total_cents, 103_000);

    let negative_legal_rate = finance_collection::compute_charges(
        100_000,
        date("2027-01-01"),
        date("2027-02-01"),
        0,
        EncargosMode::Legal,
        None,
        &[
            IndexRate {
                series: "ipca".into(),
                month: date("2027-01-01"),
                rate_ppm: 0,
            },
            IndexRate {
                series: "taxa_legal".into(),
                month: date("2027-01-01"),
                rate_ppm: -50_000,
            },
        ],
    )
    .unwrap();
    assert_eq!(negative_legal_rate.interest_cents, 0);
}

fn assert_missing_index_error() {
    let missing = finance_collection::compute_charges(
        100_000,
        date("2027-01-01"),
        date("2027-02-01"),
        0,
        EncargosMode::Legal,
        None,
        &[IndexRate {
            series: "ipca".into(),
            month: date("2027-01-01"),
            rate_ppm: 0,
        }],
    )
    .unwrap_err();
    assert!(missing.contains("índice de 01/2027 não cadastrado"));
}

#[test]
fn reminder_slots_content_and_csv_are_safe() {
    use finance_collection::next_send_slot;

    assert_eq!(next_send_slot(date("2027-03-06"), 9, 0), (date("2027-03-08"), 9, 0));
    assert_eq!(next_send_slot(date("2027-01-01"), 9, 0), (date("2027-01-04"), 9, 0));
    assert_eq!(next_send_slot(date("2027-03-08"), 6, 15), (date("2027-03-08"), 9, 0));
    assert_eq!(next_send_slot(date("2027-03-08"), 19, 0), (date("2027-03-09"), 9, 0));

    let cnj = "4000001-11.2027.8.26.0100";
    let (subject, body) = finance_collection::reminder_content(42, date("2027-03-01"), 12_300);
    assert!(subject.contains("Título nº 42"));
    assert!(subject.contains("Ref. 03/2027"));
    assert!(!subject.contains(cnj));
    assert!(body.contains("R$ 123,00"));
    assert!(!body.contains(cnj));
    assert_eq!(csv_text_cell("=SUM(A1)"), "\"'=SUM(A1)\"");
    assert_eq!(csv_text_cell("nome, \"x\""), "\"nome, \"\"x\"\"\"");
}
