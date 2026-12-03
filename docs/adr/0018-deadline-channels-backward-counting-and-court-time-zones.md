# ADR 0018: Alternate trigger, backward counting and court time zones

- **Status:** Accepted
- **Date:** 2026-12-04
- **Issues:** #103 (F3, F4, G1 of the #81 round-2 review), #104 (STF and STJ)
- **Builds on:** ADR 0011 (deterministic deadline engine), ADR 0012 (per-court calendar)

## Context

The second round of the #81 legal review decided three things the engine could not express:

- **F3.** The same act can be intimated through the DJEN and through the court's portal (Tema 1.180 STJ ×
  Res. CNJ 455/2022). Both dates must be computed and the earlier adopted, with the other shown.
- **F4.** Some deadlines run backwards from a hearing (Arts. 334 §5º, 455 §1º, 477 caput and §4º CPC). The engine
  only counted forward.
- **G1.** CPC Art. 213 parágrafo único: "O horário vigente no juízo perante o qual o ato deve ser praticado será
  considerado para fins de atendimento do prazo." The late-filing check compared days in São Paulo time.

Behaviour: docs/domain/deadlines.md §2b, hearings.md §5a, deadline-workflow.md §2.

## Decision

1. **The alternate trigger is part of `DeadlineRequest`.** `alternate_trigger: Option<AlternateTrigger { kind, date }>`,
   stored in two nullable columns on `deadlines` (`alternate_trigger_kind`, `alternate_trigger_date`). `calculate`
   runs the single-channel calculation twice and adopts the earlier fatal date (the primary on a tie); the result
   carries `channels` (both triggers and both fatal dates) and the warning `duplicate_channels`. Allowed only for a
   procedural deadline whose primary trigger is a gazette one (`availability`, `publication`) and whose alternate is a
   portal one (`intimation`, `tacit_electronic`).
   Because it lives on the request, every recalculation path (`request_for`: court-calendar reviews, publication
   reviews) keeps it, and the publication import (#82) can fill it when it matches a portal intimation to a DJEN
   publication without any engine change.
   Alternative rejected: two linked deadline rows, which would double every reminder and workflow step.
2. **Backward counting is a trigger kind.** `TriggerKind::BackwardFromEvent` (the event date is the trigger date)
   dispatches to `support::deadlines::backward`. It needs no new column, and the stored trail, warnings and
   `rule_version` work as for any deadline. It refuses doubling, substantive kinds and an alternate trigger. Every
   skipped day moves the date earlier; a last day with reduced hours or an outage moves to the previous full business
   day. The calendar load window comes from `DeadlineRequest::calendar_from()`, which reaches back before the event
   (forward deadlines keep loading from the trigger date).
3. **Time zones are data on courts and units.** Nullable IANA `time_zone` on `courts` and `court_units`, resolved by
   `models::court::time_zone_for`: the unit, its ancestors, the court, then `America/Sao_Paulo`; invalid names are
   skipped so a bad row can never break a filing. The late-filing warning and the hearing presets' event day use it.
   The engine stays zone-free (civil dates only).

## Consequences

- Stored deadlines are unchanged: without an alternate trigger the calculation is identical, and `channels` is
  `#[serde(default)]` in stored calculations.
- `rule_version` moved through `2026-12-04.1` to `.7` (`.7` applies Lei 5.010/1966 Art. 62 at the STF, #81 round 2 H4); old calculations keep their version.
- A deadline created from a hearing is not recalculated when the hearing is rescheduled (no foreign key; the link is
  the `hearing.deadline_created` log row, as for expert examinations).
- Only the TRF3 Turma Regional de Mato Grosso do Sul has a non-São Paulo zone in the seeds. Courts in other zones
  (AC, AM, MT, MS, RO, RR, parts of PA) need their rows before their filings are read correctly; until then they fall
  back to São Paulo, which flags a late filing one or two hours early (a false warning, never a missed one).
- TODO(legal): the backward boundary on reduced hours (deadlines.md §5, item 10).
