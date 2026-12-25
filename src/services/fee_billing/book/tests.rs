use super::*;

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
        client_id: Some(i64::from(version)),
    }
}

fn monthly(from: &str) -> FeeBook {
    FeeBook {
        terms: vec![terms(1, MONTHLY, 100_000, from)],
        revision: 1,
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

fn event(recognised_on: &str, amount_cents: i64, target: Option<EventTarget>) -> EventClaim {
    EventClaim {
        recognised_on: day(recognised_on),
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
        number,
        total: 2,
        due_on: day(due_on),
        amount_cents,
    }
}

fn fixed(parts: Vec<Instalment>) -> FeeBook {
    FeeBook {
        terms: vec![terms(1, FIXED, 90_000, "2027-01-01")],
        instalments: parts,
        revision: 1,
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
    book.billed_months.insert(month("2026-12"));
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
    book.events = vec![event("2027-02-05", 100_000, Some(january))];
    assert_eq!(noted(&book, "2027-02-10"), with_notes(&[("2027-02", false)]));
}

#[test]
fn an_event_below_the_price_leaves_the_month_with_a_note() {
    let mut book = monthly("2027-01-01");
    let january = EventTarget::Fee(Source::Month(month("2027-01")));
    book.events = vec![event("2027-01-20", 10_000, Some(january))];
    let months = book.due(day("2027-02-10"));
    assert_eq!(months.len(), 2);
    assert!(
        months[0].notes[0].contains("20/01/2027") && months[0].notes[0].contains("100,00"),
        "{months:?}"
    );
    assert!(months[1].notes.is_empty());
    book.events.push(event("2027-02-20", 90_000, Some(january)));
    assert_eq!(codes(&book, "2027-02-10"), ["2027-02"], "two events make up the price");
}

#[test]
fn an_event_without_an_answer_takes_nothing_and_says_so() {
    let mut book = monthly("2027-01-01");
    book.events = vec![event("2027-02-05", 100_000, None)];
    let months = with_notes(&[("2027-01", true), ("2027-02", true), ("2027-03", false)]);
    assert_eq!(noted(&book, "2027-03-10"), months);
    book.events[0].target = Some(EventTarget::Apart);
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
}

#[test]
fn an_instalment_is_due_a_month_before_its_day() {
    let mut book = fixed(vec![part(7, 1, "2027-02-10", 60_000), part(8, 2, "2027-04-10", 30_000)]);
    assert_eq!(due(&book, "2027-01-10"), []);
    assert_eq!(due(&book, "2027-01-11"), expected(&[("7", 60_000)]));
    let words = "Honorários contratuais — parcela 1 de 2";
    assert_eq!(book.due(day("2027-01-11"))[0].description, words);
    book.billed_instalments.insert(7);
    assert_eq!(due(&book, "2027-04-10"), expected(&[("8", 30_000)]));
    assert_eq!(book.missing(day("2027-04-10")), []);
}

#[test]
fn a_fixed_fee_is_never_billed_above_what_was_agreed() {
    let today = day("2027-02-01");
    let mut book = fixed(vec![part(7, 1, "2027-02-10", 90_000)]);
    assert_eq!(book.due(today).len(), 1);
    book.charged_before_cents = 10_000;
    assert_eq!(book.due(today), []);
    assert_eq!(book.missing(today), [("cobranca_diferente", 80_000)]);
    assert_eq!(fixed(Vec::new()).missing(today), [("sem_cobranca", 90_000)]);
    // A lower fee was agreed after more than it had been billed: there is nothing left to plan.
    book.billed_instalments.insert(7);
    book.terms[0].amount_cents = 10_000;
    assert_eq!((book.left_to_plan(today), book.missing(today)), (0, Vec::new()));
}

/// R$ 6.000 are billed when the parties agree R$ 4.000.
#[test]
fn a_second_fixed_fee_is_never_swallowed() {
    let today = day("2027-03-01");
    let mut book = fixed(vec![part(7, 1, "2027-02-10", 600_000)]);
    book.terms[0].amount_cents = 600_000;
    book.billed_instalments.insert(7);
    let second = terms(2, FIXED, 400_000, "2027-02-20");
    book.terms.push(Terms { adds: None, ..second });
    assert_eq!(book.missing(today), [("sem_resposta", 400_000)]);
    assert_eq!(book.unanswered(today).map(|terms| terms.version), Some(2));
    book.terms[1].adds = Some(true);
    assert_eq!(book.missing(today), [("sem_cobranca", 400_000)]);
    book.terms[1].adds = Some(false);
    assert_eq!((book.missing(today), book.left_to_plan(today)), (Vec::new(), 0));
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
    book.billed_instalments.insert(7);
    book.terms.push(terms(2, "hora", 0, "2027-03-01"));
    for adds in [true, false] {
        let mut book = book.clone();
        let again = terms(3, FIXED, 50_000, "2027-06-01");
        book.terms.push(Terms {
            adds: Some(adds),
            ..again
        });
        assert_eq!(book.missing(today), [("sem_cobranca", 50_000)], "adds: {adds}");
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
