//! Deadline engine, #81 round 2 (#103 and #104), one test group per decision. Every expected date was derived by hand
//! from a printed calendar, never by running the engine; the counting is in each test's comment. Where Gemini's own
//! example gives another date, the comment says so: the rule is followed as stated and the difference is reported.
//! Statutory text and the rule-version history: docs/domain/deadlines.md.
//!
//! The TJSP fixture below transcribes the seeded 2026–2027 TJSP days (Provimentos CSM 2.813/2025 and 2.850/2026) the
//! examples touch; `tests/deadline_round2_seeds.rs` repeats the key examples against the real seeds.

mod backward;
mod channels_and_superior_courts;
mod citation;
mod support;
