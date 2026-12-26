use super::super::claims::ChargedBy;
use super::super::instalments::Hold;
use super::*;

mod corrections;
mod replaced;

fn day(text: &str) -> Date {
    text.parse().expect("day")
}

fn month(text: &str) -> Month {
    Month::parse(text).expect("month")
}

fn terms(version: i32, kind: &str, amount_cents: i64, from: &str) -> Terms {
    Terms {
        version,
        fee_kind: kind.to_owned(),
        amount_cents,
        effective_on: day(from),
        adds: Some(false),
        replaced: None,
        client_id: Some(1),
    }
}

fn monthly(from: &str) -> FeeBook {
    FeeBook {
        terms: vec![terms(1, MONTHLY, 100_000, from)],
        client_id: Some(1),
        revision: 1,
        planned_version: 1,
        planned_on: Some(day(from)),
        first_month: Some(month(from)),
        ..FeeBook::default()
    }
}

fn code(source: Source) -> String {
    match source {
        Source::Month(month) => month.code(),
        Source::Instalment(id) => id.to_string(),
    }
}

fn due(book: &FeeBook, today: &str) -> Vec<(String, i64)> {
    let due = book.due(day(today)).into_iter();
    due.map(|due| (code(due.source), due.amount_cents)).collect()
}

fn codes(book: &FeeBook, today: &str) -> Vec<String> {
    due(book, today).into_iter().map(|due| due.0).collect()
}

fn expected(pairs: &[(&str, i64)]) -> Vec<(String, i64)> {
    pairs.iter().map(|(code, cents)| ((*code).to_owned(), *cents)).collect()
}

fn event(recognised_on: &str, amount_cents: i64, target: Option<EventTarget>) -> Claim {
    Claim {
        by: ChargedBy::Event,
        on: day(recognised_on),
        amount_cents,
        target,
    }
}

/// The months of the queue, and whether each has a note.
fn noted(book: &FeeBook, today: &str) -> Vec<(String, bool)> {
    let due = book.due(day(today)).into_iter();
    due.map(|due| (code(due.source), !due.notes.is_empty())).collect()
}

fn with_notes(pairs: &[(&str, bool)]) -> Vec<(String, bool)> {
    pairs.iter().map(|(code, note)| ((*code).to_owned(), *note)).collect()
}

fn part(id: i64, number: i32, due_on: &str, amount_cents: i64) -> Instalment {
    Instalment {
        id,
        version: 1,
        client_id: Some(1),
        number,
        total: 2,
        due_on: day(due_on),
        amount_cents,
    }
}

fn fixed(parts: Vec<Instalment>) -> FeeBook {
    FeeBook {
        terms: vec![terms(1, FIXED, 90_000, "2027-01-01")],
        client_id: Some(1),
        instalments: parts,
        revision: 1,
        planned_version: 1,
        planned_on: Some(day("2027-01-01")),
        ..FeeBook::default()
    }
}

#[test]
fn a_month_is_read_and_written() {
    assert_eq!(month("2027-03").label(), "03/2027");
    assert_eq!(month("2027-12-31").code(), "2027-12");
    assert_eq!(month("2027-12").next().code(), "2028-01");
    for wrong in ["2027-13", "2027-3", "1999-01", "2101-01", "março", ""] {
        assert_eq!(Month::parse(wrong), None, "{wrong}");
    }
}

#[test]
fn a_monthly_fee_is_due_once_for_each_month_until_now() {
    let mut book = monthly("2026-12-15");
    let all = expected(&[("2026-12", 100_000), ("2027-01", 100_000), ("2027-02", 100_000)]);
    assert_eq!(due(&book, "2027-02-01"), all);
    book.billed_months.insert(month("2026-12"), 100_000);
    assert_eq!(due(&book, "2027-02-28"), all[1..]);
}

#[test]
fn a_monthly_fee_stops_at_its_end_and_rests_in_a_pause() {
    let mut book = monthly("2027-01-01");
    book.last_month = Some(month("2027-05"));
    book.pauses = vec![(month("2027-02"), Some(month("2027-03")))];
    assert_eq!(codes(&book, "2027-09-10"), ["2027-01", "2027-04", "2027-05"]);
    book.pauses = vec![(month("2027-02"), None)];
    assert_eq!(codes(&book, "2027-09-10"), ["2027-01"], "a pause without an end");
}

#[test]
fn new_terms_count_from_the_first_whole_month() {
    let mut book = monthly("2027-01-01");
    book.terms.push(terms(2, MONTHLY, 150_000, "2027-02-10"));
    book.terms.push(terms(3, "hora", 0, "2027-04-01"));
    let months = expected(&[("2027-01", 100_000), ("2027-02", 100_000), ("2027-03", 150_000)]);
    assert_eq!(due(&book, "2027-05-01"), months, "the months before the hours stay due");
    assert!(book.covers_hours(day("2027-03-31")) && !book.covers_hours(day("2027-04-01")));
}

#[test]
fn a_fee_that_adds_to_the_monthly_one_does_not_replace_it() {
    let mut book = monthly("2027-01-01");
    let extra = terms(2, MONTHLY, 50_000, "2027-02-01");
    book.terms.push(Terms {
        adds: Some(true),
        ..extra
    });
    assert_eq!(
        due(&book, "2027-02-01"),
        expected(&[("2027-01", 100_000), ("2027-02", 150_000)])
    );
}

/// The fee of January, received and dated on 5 February.
#[test]
fn an_event_takes_the_month_that_a_person_chose() {
    let mut book = monthly("2027-01-01");
    let january = EventTarget::Fee(Source::Month(month("2027-01")));
    book.claims = vec![event("2027-02-05", 100_000, Some(january))];
    assert_eq!(noted(&book, "2027-02-10"), with_notes(&[("2027-02", false)]));
}

#[test]
fn an_event_below_the_price_leaves_the_rest_of_the_month() {
    let mut book = monthly("2027-01-01");
    let january = EventTarget::Fee(Source::Month(month("2027-01")));
    book.claims = vec![event("2027-01-20", 10_000, Some(january))];
    let months = book.due(day("2027-02-10"));
    assert_eq!(months.len(), 2);
    assert_eq!((months[0].amount_cents, months[0].subtracted_cents), (90_000, 10_000));
    assert_eq!(months[0].description, "Honorários mensais — 01/2027 (valor restante)");
    assert!(
        months[0].notes[0].contains("20/01/2027") && months[0].notes[0].contains("100,00"),
        "{months:?}"
    );
    assert!(months[1].notes.is_empty());
    book.claims.push(event("2027-02-20", 90_000, Some(january)));
    assert_eq!(codes(&book, "2027-02-10"), ["2027-02"], "two events make up the price");
}

#[test]
fn an_event_without_an_answer_takes_nothing_and_says_so() {
    let mut book = monthly("2027-01-01");
    book.claims = vec![event("2027-02-05", 100_000, None)];
    let months = with_notes(&[("2027-01", true), ("2027-02", true), ("2027-03", false)]);
    assert_eq!(noted(&book, "2027-03-10"), months);
    book.claims[0].target = Some(EventTarget::Apart);
    assert!(noted(&book, "2027-03-10").iter().all(|(_, note)| !note));
}

#[test]
fn a_closed_case_bills_until_the_month_of_its_closing() {
    let mut book = monthly("2027-01-01");
    book.closed = true;
    book.closed_in = Some(month("2027-02"));
    assert_eq!(
        noted(&book, "2027-06-10"),
        with_notes(&[("2027-01", false), ("2027-02", false)])
    );
    book.closed_in = None;
    let months = with_notes(&[("2027-01", true), ("2027-02", true), ("2027-03", true)]);
    assert_eq!(noted(&book, "2027-03-10"), months, "nobody wrote the day down");
}

#[test]
fn a_new_monthly_fee_after_the_end_of_the_plan_is_missing() {
    let mut book = monthly("2027-01-01");
    book.last_month = Some(month("2027-12"));
    assert_eq!(book.missing(day("2028-02-10")), [], "it ended as planned");
    book.terms.push(terms(2, MONTHLY, 150_000, "2028-01-01"));
    assert_eq!(book.missing(day("2027-12-10")), []);
    assert_eq!(book.missing(day("2028-02-10")), [("fora_do_periodo", 150_000)]);
    // Also when somebody saved the plan before the new fee began, when nothing was missing yet.
    (book.planned_version, book.planned_on) = (2, Some(day("2027-12-10")));
    assert_eq!(book.missing(day("2028-02-10")), [("fora_do_periodo", 150_000)]);
    book.planned_on = Some(day("2028-02-10"));
    assert_eq!(book.missing(day("2028-02-10")), [], "that person knew it");
}

#[test]
fn an_instalment_is_due_a_month_before_its_day() {
    let mut book = fixed(vec![part(7, 1, "2027-02-10", 60_000), part(8, 2, "2027-04-10", 30_000)]);
    assert_eq!(due(&book, "2027-01-10"), []);
    assert_eq!(due(&book, "2027-01-11"), expected(&[("7", 60_000)]));
    let words = "Honorários contratuais — parcela 1 de 2";
    assert_eq!(book.due(day("2027-01-11"))[0].description, words);
    book.billed_instalments.insert(7, 60_000);
    assert_eq!(due(&book, "2027-04-10"), expected(&[("8", 30_000)]));
    assert_eq!(book.missing(day("2027-04-10")), []);
}

#[test]
fn a_fixed_fee_is_never_billed_above_what_was_agreed() {
    let today = day("2027-02-01");
    let mut book = fixed(vec![part(7, 1, "2027-02-10", 90_000)]);
    assert_eq!(book.due(today).len(), 1);
    book.charged_before.insert(1, 10_000);
    assert_eq!(book.due(today), []);
    assert_eq!(book.missing(today), [("cobranca_diferente", 80_000)]);
    assert_eq!(fixed(Vec::new()).missing(today), [("sem_cobranca", 90_000)]);
    // More was agreed than what the instalments charge.
    let mut higher = fixed(vec![part(7, 1, "2027-02-10", 90_000)]);
    higher.terms[0].amount_cents = 100_000;
    assert_eq!(
        (higher.due(today), higher.missing(today)),
        (vec![], vec![("cobranca_diferente", 100_000)])
    );
    // A lower fee was agreed after more than it had been billed: there is nothing left to plan.
    book.billed_instalments.insert(7, 90_000);
    book.terms[0].amount_cents = 10_000;
    assert_eq!((book.left_to_plan(today), book.missing(today)), (0, Vec::new()));
    let fixed = book.fixed(today);
    assert_eq!(fixed.above_price(&fixed.all()[0]), Some(90_000));
}

/// R$ 6.000 are billed when the parties agree R$ 4.000.
#[test]
fn a_second_fixed_fee_is_never_swallowed() {
    let today = day("2027-03-01");
    let mut book = fixed(vec![part(7, 1, "2027-02-10", 600_000)]);
    book.terms[0].amount_cents = 600_000;
    book.billed_instalments.insert(7, 600_000);
    let second = terms(2, FIXED, 400_000, "2027-02-20");
    book.terms.push(Terms { adds: None, ..second });
    assert_eq!(book.missing(today), [("sem_resposta", 400_000)]);
    assert_eq!(book.unanswered(today).map(|terms| terms.version), Some(2));
    book.terms[1].adds = Some(true);
    assert_eq!(book.missing(today), [("sem_cobranca", 400_000)]);
    book.terms[1].adds = Some(false);
    let missing = [("fixo_ja_cobrado", 200_000)];
    assert_eq!((&book.missing(today)[..], book.left_to_plan(today)), (&missing[..], 0));
}

#[test]
fn instalments_until_another_kind_of_fee_stay_due() {
    let mut book = fixed(vec![part(7, 1, "2027-02-10", 60_000), part(8, 2, "2027-04-10", 30_000)]);
    book.terms.push(terms(2, "hora", 0, "2027-03-01"));
    assert_eq!(due(&book, "2027-05-01"), expected(&[("7", 60_000)]));
    assert_eq!(book.missing(day("2027-05-01")), [("parcelas_substituidas", 30_000)]);
}

/// The first fixed fee ended with R$ 600 of it billed. What was billed is not taken from the second one.
#[test]
fn a_fixed_fee_that_begins_again_counts_from_zero() {
    let today = day("2027-06-10");
    let mut book = fixed(vec![part(7, 1, "2027-02-10", 60_000)]);
    book.billed_instalments.insert(7, 60_000);
    book.terms.push(terms(2, "hora", 0, "2027-03-01"));
    for adds in [true, false] {
        let mut book = book.clone();
        let again = terms(3, FIXED, 50_000, "2027-06-01");
        book.terms.push(Terms {
            adds: Some(adds),
            ..again
        });
        let missing = [("fixo_sem_cobranca", 30_000), ("sem_cobranca", 50_000)];
        assert_eq!(book.missing(today), missing, "adds: {adds}");
    }
}

#[test]
fn a_fee_without_a_plan_says_so() {
    let mut book = monthly("2027-01-01");
    let today = day("2027-02-01");
    book.first_month = None;
    assert_eq!(book.due(today), []);
    assert_eq!(book.missing(today), [("sem_cobranca", 100_000)]);
    let sources = book.open_sources(today).into_iter().map(|due| code(due.source));
    let months = ["2027-01", "2027-02", "2027-03"];
    assert_eq!(
        sources.collect::<Vec<_>>(),
        months,
        "an event can name a month before there is a plan"
    );
    book.terms = vec![terms(1, "hora", 0, "2027-01-01")];
    assert_eq!(book.missing(today), []);
}

/// An invoice charged the rest of January. The event of the other part is cancelled later.
#[test]
fn a_part_that_an_invoice_left_out_comes_back_when_its_event_goes_away() {
    let today = day("2027-01-20");
    let january = Source::Month(month("2027-01"));
    let mut book = monthly("2027-01-01");
    book.claims = vec![event("2027-01-10", 40_000, Some(EventTarget::Fee(january)))];
    book.billed_months.insert(month("2027-01"), 60_000);
    assert_eq!((book.due(today), book.missing(today)), (vec![], vec![]));
    assert!(book.charged_months().contains(&month("2027-01")));
    book.claims.clear();
    assert_eq!(book.due(today), [], "the month itself is on an invoice");
    assert_eq!(book.missing(today), [("abatimento_desfeito", 40_000)]);
    let open = book.open_sources(today).into_iter().find(|due| due.source == january);
    assert_eq!(
        open.map(|due| due.amount_cents),
        Some(40_000),
        "a new event can name it"
    );
}

/// R$ 12.000 with R$ 10.000 typed as charged, then hours, then a new fixed fee of R$ 6.000.
#[test]
fn what_was_typed_as_charged_belongs_to_the_fee_of_that_time() {
    let today = day("2027-06-10");
    let mut book = fixed(vec![part(7, 1, "2027-02-10", 200_000)]);
    book.terms[0].amount_cents = 1_200_000;
    book.charged_before.insert(1, 1_000_000);
    assert_eq!(book.missing(today), []);
    book.terms.push(terms(2, "hora", 0, "2027-04-01"));
    book.terms.push(terms(3, FIXED, 600_000, "2027-06-01"));
    let fixed = book.fixed(today);
    let typed: Vec<i64> = fixed.all().iter().map(|fee| fixed.charged_before(fee)).collect();
    assert_eq!((typed, book.left_to_plan(today)), (vec![1_000_000, 0], 600_000));
    assert_eq!(book.missing(today), [("sem_cobranca", 600_000)]);
    assert_eq!(due(&book, "2027-06-10"), expected(&[("7", 200_000)]), "still owed");
}

/// The same client agrees a new price in the place of the old one: it is the same fee, and what was charged counts.
#[test]
fn a_new_price_of_the_same_fixed_fee_keeps_what_was_charged() {
    let today = day("2027-06-10");
    let mut book = fixed(vec![part(7, 1, "2027-02-10", 30_000)]);
    book.billed_instalments.insert(7, 30_000);
    book.terms.push(terms(2, FIXED, 120_000, "2027-06-01"));
    assert_eq!(book.left_to_plan(today), 90_000);
}

/// A has 12 of R$ 1.000, three of them billed. The case passes to B with a fixed fee of its own.
#[test]
fn instalments_stay_with_the_client_who_agreed_them() {
    let today = day("2027-06-10");
    let parts = (1..=12).map(|number| part(i64::from(number), number, &format!("2027-{number:02}-10"), 100_000));
    let mut book = fixed(parts.collect());
    book.terms[0].amount_cents = 1_200_000;
    book.billed_instalments = BTreeMap::from([(1, 100_000), (2, 100_000), (3, 100_000)]);
    let new = terms(2, FIXED, 500_000, "2027-06-15");
    book.terms.push(Terms {
        client_id: Some(2),
        ..new
    });
    book.client_id = Some(2);
    let today_later = day("2027-06-20");
    let owed: Vec<_> = book
        .due(today_later)
        .into_iter()
        .map(|due| (code(due.source), due.client_id))
        .collect();
    let own = |id: &str| (id.to_owned(), Some(1));
    assert_eq!(owed, [own("4"), own("5"), own("6")]);
    assert_eq!(book.fixed(today_later).hold(&book.instalments[3]), Hold::Earlier);
    assert_eq!(book.left_to_plan(today_later), 500_000);
    assert_eq!(book.fixed(today).planned().and_then(|fee| fee.client_id), Some(1));
}

/// The case was closed on 10/03 and opened again on 05/10.
#[test]
fn the_months_between_a_closing_and_a_reopening_need_a_look() {
    let mut book = monthly("2027-01-01");
    book.reopened = vec![(Some(month("2027-03")), month("2027-10"))];
    let notes: Vec<_> = book.due(day("2027-10-20")).into_iter().map(|due| due.notes).collect();
    let noted: Vec<bool> = notes.iter().map(|notes| !notes.is_empty()).collect();
    assert_eq!(noted, [false, false, false, true, true, true, true, true, true, false]);
    assert!(notes[3][0].contains("de 04/2027 a 09/2027"), "{notes:?}");
    assert!(notes[3..9].iter().all(|note| *note == notes[3]));
}
