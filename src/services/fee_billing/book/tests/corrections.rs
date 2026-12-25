//! A price that is corrected, a fee that is replaced from its beginning, and what is given up.
use super::super::super::replan::{Refusal, Said};
use super::*;

/// R$ 12.000 in twelve instalments, three of them billed.
fn a_year() -> FeeBook {
    let parts = (1..=12).map(|number| part(i64::from(number), number, &format!("2027-{number:02}-10"), 100_000));
    let mut book = fixed(parts.collect());
    book.terms[0].amount_cents = 1_200_000;
    book.billed_instalments = BTreeMap::from([(1, 100_000), (2, 100_000), (3, 100_000)]);
    book
}

fn said<'a>(instalments: &'a [(Date, i64)], given_up: &'a [i64], charged_before_cents: i64) -> Said<'a> {
    Said {
        given_up,
        given_up_rests: &[],
        instalments,
        charged_before_cents,
    }
}

/// The firm mends R$ 12.000 to R$ 10.000 with the same first day, or with an earlier one.
#[test]
fn a_corrected_fixed_fee_keeps_what_was_billed() {
    let today = day("2027-04-05");
    for from in ["2027-01-01", "2026-12-20", "2027-03-15"] {
        let mut book = a_year();
        book.terms.push(terms(2, FIXED, 1_000_000, from));
        assert_eq!((book.due(today), book.left_to_plan(today)), (vec![], 700_000), "{from}");
        assert_eq!(book.missing(today), [("cobranca_diferente", 700_000)], "{from}");
        let instalments = [(day("2027-04-10"), 700_000)];
        let replan = book.replan(today, &said(&instalments, &[], 0)).expect("plan");
        assert_eq!((replan.version, replan.removed.len()), (Some(1), 9), "{from}");
        assert_eq!((replan.added[0].number, replan.added[0].total), (4, 4), "{from}");
    }
}

/// Hours, or a retainer, take its place from its first day or before.
#[test]
fn a_fixed_fee_replaced_from_its_beginning_offers_nothing() {
    let today = day("2027-04-05");
    for (kind, from) in [("hora", "2027-01-01"), (MONTHLY, "2026-12-20")] {
        let mut book = a_year();
        book.terms.push(terms(2, kind, 0, from));
        assert_eq!(book.due(today), [], "{kind}");
        assert_eq!(book.missing(today), [("parcelas_substituidas", 900_000)], "{kind}");
        assert!(
            !book
                .open_sources(today)
                .iter()
                .any(|due| matches!(due.source, Source::Instalment(_)))
        );
    }
}

/// R$ 10.000 for the first instance, all billed. The fee for the appeal is typed as if it took its place.
fn an_appeal(price: i64) -> FeeBook {
    let mut book = fixed(vec![part(7, 1, "2027-02-10", 1_000_000)]);
    book.terms[0].amount_cents = 1_000_000;
    book.billed_instalments.insert(7, 1_000_000);
    book.terms.push(terms(2, FIXED, price, "2027-04-01"));
    book
}

/// The case is of B now. The total of both fees would be a new one of B, so the notice names another way.
#[test]
fn the_total_of_both_fees_is_no_way_back_for_another_client() {
    let mut book = an_appeal(500_000);
    book.terms.push(Terms {
        client_id: Some(2),
        ..terms(3, FIXED, 1_500_000, "2027-04-01")
    });
    assert_eq!(book.missing(day("2027-04-05")), [("sem_cobranca", 1_500_000)]);
}

#[test]
fn a_further_fee_that_replaces_a_billed_one_is_not_silent() {
    let today = day("2027-04-05");
    // As much as the first one, or less.
    for (price, above) in [(500_000, 500_000), (1_000_000, 0)] {
        let mut book = an_appeal(price);
        let said = |book: &FeeBook| {
            let fixed = book.fixed(today);
            (book.missing(today), fixed.above_price(&fixed.all()[0]))
        };
        assert_eq!(said(&book), (vec![("fixo_ja_cobrado", above)], Some(above)));
        // The whole of both is what the notice asks for. The same fee once more, on top, is used up again.
        for (adds, cents, left) in [(false, 1_000_000 + price, price), (true, price, price - above)] {
            let mut book = book.clone();
            let third = terms(3, FIXED, cents, "2027-04-01");
            book.terms.push(Terms {
                adds: Some(adds),
                ..third
            });
            let expected = if left > 0 {
                ("sem_cobranca", left)
            } else {
                ("fixo_ja_cobrado", 0)
            };
            assert_eq!(book.missing(today), [expected], "{price}, adds: {adds}");
        }
        // Somebody saw it and saved the plan. What was charged above the price stays on the page of the case.
        (book.planned_version, book.planned_on) = (2, Some(today));
        assert_eq!(said(&book), (vec![], (above > 0).then_some(above)));
    }
}

/// A agreed R$ 6.000, half of it billed. B adds R$ 4.000, and the firm gives up what A owes.
#[test]
fn what_is_given_up_is_owed_by_nobody() {
    let today = day("2027-02-01");
    let mut book = fixed(vec![
        part(7, 1, "2027-02-10", 300_000),
        part(8, 2, "2027-02-20", 300_000),
    ]);
    book.terms[0].amount_cents = 600_000;
    book.billed_instalments.insert(7, 300_000);
    book.client_id = Some(2);
    book.terms.push(Terms {
        adds: Some(true),
        client_id: Some(2),
        ..terms(2, FIXED, 400_000, "2027-02-01")
    });
    assert_eq!(book.left_to_plan(today), 400_000);
    let instalments = [(day("2027-03-10"), 400_000)];
    let replan = book.replan(today, &said(&instalments, &[8], 0)).expect("plan");
    assert_eq!((replan.added[0].version, replan.added[0].client_id), (2, Some(2)));
    let given_up = book.instalments.pop().expect("instalment");
    book.given_up.push(given_up);
    book.instalments.push(Instalment {
        id: 9,
        ..replan.added[0].clone()
    });
    assert_eq!(book.missing(today), []);
    // The next time that somebody saves the plan it still counts as done.
    let again = book.replan(today, &said(&instalments, &[], 0)).expect("plan");
    assert_eq!(again.removed, [9]);
    let refused = book.replan(today, &said(&[], &[], 0)).expect_err("refusal");
    assert_eq!(
        refused,
        Refusal::Total {
            planned: 0,
            left: 400_000
        }
    );
}

/// An old agreement without a client, planned while the case was of A. Then the case passes to B.
#[test]
fn a_fee_without_a_client_is_of_whoever_it_was_planned_for() {
    let today = day("2027-02-01");
    let mut book = fixed(vec![part(7, 1, "2027-02-10", 90_000)]);
    book.terms[0].client_id = None;
    book.client_id = Some(2);
    assert_eq!(book.clients(), [1, 2]);
    book.terms.push(Terms {
        client_id: Some(2),
        ..terms(2, FIXED, 50_000, "2027-02-01")
    });
    let fees: Vec<_> = book
        .fixed(today)
        .all()
        .iter()
        .map(|fee| (fee.version, fee.client_id))
        .collect();
    assert_eq!(fees, [(1, Some(1)), (2, Some(2))]);
}

/// R$ 1.000 for January are billed, and then R$ 1.500 agreed from the same day.
#[test]
fn a_higher_price_for_a_billed_month_leaves_a_difference() {
    let today = day("2027-01-20");
    let mut book = monthly("2027-01-01");
    book.billed_months.insert(month("2027-01"), 100_000);
    book.terms.push(terms(2, MONTHLY, 150_000, "2027-01-01"));
    assert_eq!(
        (book.due(today), book.missing(today)),
        (vec![], vec![("abatimento_desfeito", 50_000)])
    );
    assert_eq!(book.open_sources(today)[0].amount_cents, 50_000);
}

/// A monthly fee from February, planned from February. Then the firm mends its start to January.
#[test]
fn a_month_that_a_correction_adds_before_the_plan_is_missing() {
    let today = day("2027-03-10");
    let mut book = monthly("2027-02-01");
    book.terms.push(terms(2, MONTHLY, 100_000, "2027-01-01"));
    assert_eq!(codes(&book, "2027-03-10"), ["2027-02", "2027-03"]);
    assert_eq!(book.missing(today), [("fora_do_periodo", 100_000)]);
    // Somebody saved the plan again and left January out.
    (book.planned_version, book.planned_on) = (2, Some(today));
    assert_eq!(book.missing(today), []);
}

/// A and B each agreed a fixed fee. A new one that names nobody goes on with one of them, not with both.
#[test]
fn a_fee_without_a_client_never_joins_two_clients() {
    let today = day("2027-02-01");
    let mut book = fixed(Vec::new());
    let new = |version, adds, client_id| Terms {
        adds: Some(adds),
        client_id,
        ..terms(version, FIXED, 50_000, "2027-01-20")
    };
    book.terms.extend([new(2, true, Some(2)), new(3, false, None)]);
    let clients: Vec<_> = book.fixed(today).all().iter().map(|fee| fee.client_id).collect();
    assert_eq!(clients, [Some(1), Some(2)]);
}
