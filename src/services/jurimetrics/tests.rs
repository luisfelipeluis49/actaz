use laravel::time::civil;

use super::*;

fn fact(id: i64, outcome: &str, area: &str, court: &str) -> Fact {
    Fact {
        case_id: id,
        area: Some(area.to_owned()),
        court: Some(court.to_owned()),
        district: None,
        phase: Some("knowledge".to_owned()),
        client_polo: None,
        responsible: Some(1),
        client_kind: Some("pf"),
        outcome: outcome.to_owned(),
        outcome_at: civil::date(2026, 6, 10),
        opened_on: Some(civil::date(2026, 6, 1)),
    }
}

fn many(count: i64, outcome: &str, area: &str, court: &str, from_id: i64) -> Vec<Fact> {
    (0..count).map(|i| fact(from_id + i, outcome, area, court)).collect()
}

fn many_with_polo(count: i64, outcome: &str, area: &str, court: &str, polo: Option<&str>, from_id: i64) -> Vec<Fact> {
    many(count, outcome, area, court, from_id)
        .into_iter()
        .map(|mut f| {
            f.client_polo = polo.map(str::to_owned);
            f
        })
        .collect()
}

#[test]
fn wilson_matches_the_published_values() {
    // z = 1.96. 0/10 -> [0, 27.75%], 5/10 -> [23.66%, 76.34%], 10/10 -> [72.25%, 100%].
    assert_eq!(wilson_bp(0, 10), (0, 2775));
    assert_eq!(wilson_bp(5, 10), (2366, 7634));
    assert_eq!(wilson_bp(10, 10), (7225, 10000));
    assert_eq!(wilson_bp(8, 10), (4902, 9433));
}

#[test]
fn wilson_stays_inside_the_unit_interval_and_handles_empty() {
    assert_eq!(wilson_bp(0, 0), (0, 0));
    assert_eq!(wilson_bp(-3, 10).0, 0);
    assert_eq!(wilson_bp(30, 10).1, 10000);
}

#[test]
fn rates_round_half_up_in_basis_points() {
    assert_eq!(rate_bp(1, 3), 3333);
    assert_eq!(rate_bp(2, 3), 6667);
    assert_eq!(rate_bp(1, 8), 1250);
    assert_eq!(rate_bp(0, 0), 0);
}

#[test]
fn summary_defines_success_over_merits_and_settlement_over_all() {
    let mut facts = many(3, "procedente", "a", "tj", 1);
    facts.extend(many(1, "parcialmente_procedente", "a", "tj", 10));
    facts.extend(many(2, "improcedente", "a", "tj", 20));
    facts.extend(many(4, "acordo", "a", "tj", 30));
    let refs: Vec<&Fact> = facts.iter().collect();
    let summary = summarize(&refs);
    assert_eq!(
        (summary.n, summary.merits, summary.successes, summary.settlements),
        (10, 6, 4, 4)
    );
    assert_eq!(summary.success_bp, Some(6667));
    assert_eq!(summary.settlement_bp, Some(4000));
    assert_eq!(summary.average_days, Some(9));
}

#[test]
fn rates_are_withheld_below_the_small_cell_floor() {
    let facts = many(4, "procedente", "a", "tj", 1);
    let refs: Vec<&Fact> = facts.iter().collect();
    let summary = summarize(&refs);
    assert_eq!(summary.n, 4);
    assert_eq!(
        (summary.success_bp, summary.settlement_bp, summary.average_days),
        (None, None, None)
    );
    assert_eq!((summary.success_low_bp, summary.success_high_bp), (None, None));
}

#[test]
fn groups_below_five_cases_are_dropped_without_a_placeholder() {
    let mut facts = many(5, "procedente", "direito-do-trabalho", "TRT", 1);
    facts.extend(many(4, "improcedente", "direito-tributario", "TRF", 100));
    let groups = aggregate(&facts, "area", &Names::new());
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].label, "Direito do Trabalho");
    assert_eq!(groups[0].summary.n, 5);
}

#[test]
fn overview_reports_nothing_when_the_whole_history_is_tiny() {
    let facts = many(4, "procedente", "a", "tj", 1);
    let overview = overview(&facts, &Names::new());
    assert!(overview.total.is_none());
    assert!(overview.distribution.is_empty());
    assert!(overview.dimensions.iter().all(|table| table.groups.is_empty()));
}

#[test]
fn distribution_drops_small_cells_and_keeps_outcome_order() {
    let mut facts = many(6, "acordo", "a", "tj", 1);
    facts.extend(many(5, "procedente", "a", "tj", 10));
    facts.extend(many(2, "outro", "a", "tj", 20));
    let rows = distribution(&facts);
    assert_eq!(rows, vec![("procedente".to_owned(), 5), ("acordo".to_owned(), 6)]);
}

#[test]
fn estimate_needs_ten_merits_cases_and_prefers_area_and_court() {
    let mut facts = many(6, "procedente", "a", "tj", 1);
    facts.extend(many(4, "improcedente", "a", "tj", 10));
    facts.extend(many(10, "improcedente", "a", "outro-tribunal", 30));
    let found = estimate(&facts, 999, Some("a"), Some("tj"), None).expect("ten similar cases");
    assert_eq!(found.basis, Basis::AreaCourt);
    assert_eq!((found.sample, found.success_bp), (10, 6000));
    assert_eq!((found.low_bp, found.high_bp), (3127, 8318));
}

#[test]
fn estimate_falls_back_to_the_area_and_never_reports_a_thin_sample() {
    let mut facts = many(9, "procedente", "a", "tj", 1);
    facts.extend(many(5, "improcedente", "a", "outro-tribunal", 30));
    let found = estimate(&facts, 999, Some("a"), Some("tj"), None).expect("fourteen in the area");
    assert_eq!(found.basis, Basis::Area);
    assert_eq!(found.sample, 14);
    assert!(estimate(&facts[..9], 999, Some("a"), Some("tj"), None).is_none());
    assert!(estimate(&facts, 999, Some("outra-area"), Some("tj"), None).is_none());
    assert!(estimate(&facts, 999, None, Some("tj"), None).is_none());
}

#[test]
fn estimate_excludes_the_selected_case_itself() {
    let facts = many(10, "procedente", "a", "tj", 1);
    assert!(estimate(&facts, 3, Some("a"), Some("tj"), None).is_none());
    assert!(estimate(&facts, 99, Some("a"), Some("tj"), None).is_some());
}

#[test]
fn estimate_narrows_by_area_court_polo_then_area_polo_then_area_court_then_area() {
    let mut facts = many_with_polo(8, "procedente", "a", "tj", Some("ativo"), 1);
    facts.extend(many_with_polo(2, "improcedente", "a", "tj", Some("ativo"), 20));
    facts.extend(many_with_polo(10, "improcedente", "a", "outro", Some("ativo"), 40));
    facts.extend(many_with_polo(10, "improcedente", "a", "tj", Some("passivo"), 60));

    let exact = estimate(&facts, 999, Some("a"), Some("tj"), Some("ativo")).expect("area+court+polo");
    assert_eq!(exact.basis, Basis::AreaCourtPolo);
    assert_eq!((exact.sample, exact.success_bp), (10, 8000));

    // Only 9 in (a, tj, ativo) after excluding case 1 -> falls back to (a, ativo) with 19 cases (7/19).
    let by_area_polo = estimate(&facts, 1, Some("a"), Some("tj"), Some("ativo")).expect("area+polo");
    assert_eq!(by_area_polo.basis, Basis::AreaPolo);
    assert_eq!((by_area_polo.sample, by_area_polo.success_bp), (19, rate_bp(7, 19)));

    // Terceiro has 0 cases -> falls back to (a, tj) with 20 cases (8/20).
    let by_area_court = estimate(&facts, 999, Some("a"), Some("tj"), Some("terceiro")).expect("area+court");
    assert_eq!(by_area_court.basis, Basis::AreaCourt);
    assert_eq!((by_area_court.sample, by_area_court.success_bp), (20, 4000));

    // Unknown court + terceiro -> falls back to (a) with 30 cases (8/30).
    let by_area = estimate(&facts, 999, Some("a"), Some("stj"), Some("terceiro")).expect("area");
    assert_eq!(by_area.basis, Basis::Area);
    assert_eq!((by_area.sample, by_area.success_bp), (30, rate_bp(8, 30)));
}

#[test]
fn polo_dimension_suppresses_small_cells_and_computes_metrics_per_polo() {
    let mut facts = many_with_polo(4, "procedente", "a", "tj", Some("ativo"), 1);
    facts.extend(many_with_polo(2, "improcedente", "a", "tj", Some("ativo"), 10));
    facts.extend(many_with_polo(2, "acordo", "a", "tj", Some("ativo"), 20));
    facts.extend(many_with_polo(5, "improcedente", "a", "tj", Some("passivo"), 30));
    // 4 terceiro cases -> below MIN_CELL (5), must be dropped without a placeholder.
    facts.extend(many_with_polo(4, "procedente", "a", "tj", Some("terceiro"), 40));

    let groups = aggregate(&facts, "polo", &Names::new());
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].key, "ativo");
    assert_eq!(groups[0].label, "Polo ativo");
    assert_eq!(
        (
            groups[0].summary.n,
            groups[0].summary.merits,
            groups[0].summary.success_bp
        ),
        (8, 6, Some(6667))
    );
    assert_eq!(
        (groups[0].summary.settlement_bp, groups[0].summary.average_days),
        (Some(2500), Some(9))
    );
    assert_eq!(groups[1].key, "passivo");
    assert_eq!(groups[1].label, "Polo passivo");
    assert_eq!((groups[1].summary.n, groups[1].summary.success_bp), (5, Some(0)));
}

#[test]
fn filter_applies_period_responsible_and_polo() {
    let mut facts = many_with_polo(4, "procedente", "a", "tj", Some("ativo"), 1);
    facts[0].responsible = Some(2);
    facts[1].outcome_at = civil::date(2025, 1, 1);
    facts[2].client_polo = Some("passivo".to_owned());
    let kept = filter(
        facts,
        civil::date(2026, 6, 1),
        civil::date(2026, 7, 1),
        Some(1),
        Some("ativo"),
    );
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].case_id, 4);
}
