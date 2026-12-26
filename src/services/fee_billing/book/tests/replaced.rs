//! A new version that takes the place of some of the fees in force (#519, ADR 0099).
use super::super::super::standing::{standing, ticked};
use super::super::super::terms::mixes_clients;
use super::*;

fn on_top(terms: Terms) -> Terms {
    Terms {
        adds: Some(true),
        ..terms
    }
}

fn in_place_of(versions: &[i32], terms: Terms) -> Terms {
    Terms {
        replaced: Some(versions.to_vec()),
        ..terms
    }
}

/// The fixed price of 6.000 and a monthly fee on top. Only the price is corrected.
#[test]
fn the_monthly_fee_goes_on_when_only_the_fixed_one_is_replaced() {
    let mut book = monthly("2027-01-01");
    book.terms.push(on_top(terms(2, FIXED, 600_000, "2027-01-01")));
    let new = terms(3, FIXED, 500_000, "2027-02-01");
    book.terms.push(in_place_of(&[2], new.clone()));
    let today = day("2027-03-10");
    assert_eq!(codes(&book, "2027-03-10"), ["2027-01", "2027-02", "2027-03"]);
    assert_eq!(book.missing(today), [("sem_cobranca", 500_000)]);
    // An agreement without a list keeps its meaning: it replaced both.
    book.terms[2] = new;
    assert_eq!(codes(&book, "2027-03-10"), ["2027-01"]);
}

/// The third version corrects the second, which had taken the place of the first.
#[test]
fn what_a_replaced_version_had_replaced_does_not_come_back() {
    let mut book = monthly("2027-01-01");
    book.terms.push(terms(2, MONTHLY, 120_000, "2027-03-01"));
    book.terms.push(on_top(terms(3, "hora", 0, "2027-01-01")));
    book.terms
        .push(in_place_of(&[2], terms(4, MONTHLY, 130_000, "2027-02-01")));
    let amounts: Vec<i64> = book.due(day("2027-03-10")).iter().map(|due| due.amount_cents).collect();
    assert_eq!(amounts, [100_000, 130_000, 130_000]);
}

/// Two amounts that a client agreed one on top of the other are one fixed fee: they are listed and replaced together.
#[test]
fn a_fixed_fee_of_two_versions_is_replaced_as_one() {
    let agreed = [
        terms(1, FIXED, 600_000, "2027-01-01"),
        on_top(terms(2, FIXED, 100_000, "2027-01-10")),
        on_top(terms(3, MONTHLY, 50_000, "2027-01-10")),
    ];
    let fees = standing(&agreed);
    let shown: Vec<_> = fees.iter().map(|fee| (fee.newest(), fee.amount_cents)).collect();
    assert_eq!(shown, [(2, 700_000), (3, 50_000)]);
    assert_eq!(ticked(&fees, &[2]), Some(vec![1, 2]));
    assert_eq!(ticked(&fees, &[3, 2]), Some(vec![1, 2, 3]));
    // Nothing, half of a fee, or one that is not there: nobody guesses.
    for unclear in [&[] as &[i32], &[1], &[2, 9]] {
        assert_eq!(ticked(&fees, unclear), None);
    }
}

/// Two clients cannot owe the same month, but one can follow the other.
#[test]
fn a_month_is_owed_by_one_client() {
    let other = Terms {
        client_id: Some(2),
        ..terms(2, MONTHLY, 50_000, "2027-02-01")
    };
    let first = terms(1, MONTHLY, 100_000, "2027-01-01");
    assert!(mixes_clients(&[first.clone(), on_top(other.clone())]));
    assert!(!mixes_clients(&[first, other]));
}
