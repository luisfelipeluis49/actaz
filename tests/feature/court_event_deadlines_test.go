package feature_test

import (
	"fmt"
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/tests"
)

func derivedBody(rule, triggerDate string) map[string]any {
	return map[string]any{
		"rule": rule, "title": "Quesitos e assistente técnico", "trigger_kind": "availability", "trigger_date": triggerDate, "soft_offset_days": 2,
	}
}

func TestArt465DeadlineIsCreatedThroughTheEngine(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	exam := w.firm.Examination(w.kase.ID)
	body := override(derivedBody("art_465_1", "2026-09-04"), map[string]any{"assignee_id": w.firm.Staff().User.ID})
	wantSaved(t, w.admin.Client().WithoutRedirects().PostJSON(fmt.Sprintf("%s/%d/prazos", examinationsPath, exam.ID), body))

	// Availability Fri 04/09/2026, Mon 07/09 holiday → publication Tue 08/09 → 15 business days → Tue 29/09/2026;
	// the internal target is 2 business days earlier, Fri 25/09/2026 (the scenario of tests/deadlines.rs).
	wantArt465Stored(t, w)
	meta := courtLogs(t, w.firm, "ExpertExamination", exam.ID)["expert_examination.deadline_created"]
	if meta["rule"] != "art_465_1" || meta["legal_basis"] != "Art. 465 §1º CPC" || meta["deadline_id"] != float64(storedDeadlines(t, w)[0].ID) {
		t.Fatalf("audit metadata = %v", meta)
	}
}

func wantArt465Stored(t testing.TB, w calendarWorld) {
	t.Helper()

	got := storedDeadlines(t, w)[0]
	wantDate(t, "fatal", got.FatalDeadline, "2026-09-29")
	wantDate(t, "soft", got.SoftDeadline, "2026-09-25")
	wantDate(t, "publication", *got.PublicationDate, "2026-09-08")
	if got.Title != "Quesitos e assistente técnico (Art. 465 §1º CPC)" || *got.Length != 15 || *got.CourtRef != "8.26" || got.Calculation.V.RuleVersion != deadlines.RuleVersion {
		t.Fatalf("stored %+v", got)
	}
	wantLog(t, w, "deadline.created", got.ID)
}

func TestArt477DeadlineSupportsDoublingAndKeepsItsCitation(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	exam := w.firm.Examination(w.kase.ID, func(e *models.ExpertExamination) { e.Status = "report_filed" })
	path := fmt.Sprintf("%s/%d/prazos", examinationsPath, exam.ID)
	// 15 days doubled for the Fazenda Pública (Art. 183), published Mon 02/03/2026: 30 business days. The TJSP calendar
	// skips Quinta-feira Santa 02/04 and Sexta-feira da Paixão 03/04, so the fatal date is Wed 15/04/2026.
	wantSaved(t, w.admin.Client().WithoutRedirects().PostJSON(path, map[string]any{
		"rule": "art_477_1", "title": "Manifestação sobre o laudo — Art. 477 §1º CPC", "trigger_kind": "publication",
		"trigger_date": "2026-03-02", "doubled_reason": "public_treasury", "soft_offset_days": 0,
	}))
	got := storedDeadlines(t, w)[0]
	wantDate(t, "fatal", got.FatalDeadline, "2026-04-15")
	if got.Title != "Manifestação sobre o laudo — Art. 477 §1º CPC" || *got.Length != 15 {
		t.Fatalf("stored %+v", got)
	}
	wantDerivedRequired(t, w, path)
}

func wantDerivedRequired(t testing.TB, w calendarWorld, path string) {
	t.Helper()

	res := tests.JSON(w.admin.Client()).PostJSON(path, map[string]any{"rule": "art_999", "soft_offset_days": 2})
	res.AssertInvalidMessage("rule", "Selecione um prazo válido.")
	res.AssertInvalidMessage("title", "Informe o título do prazo.")
	res.AssertInvalidMessage("trigger_kind", "Selecione o marco inicial.")
	res.AssertInvalidMessage("trigger_date", "Informe a data da intimação.")
}

func TestHearingDeadlinesCountBackFromTheHearingDay(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	hearing := w.firm.Hearing(w.kase.ID, func(h *models.Hearing) { h.StartsAt = agendaUTC(t, "2026-12-21T02:30:00Z") })
	path := fmt.Sprintf("%s/%d/prazos", hearingsPath, hearing.ID)
	body := map[string]any{"rule": "art_334_5", "title": "Desinteresse na autocomposição", "soft_offset_days": 0}
	wantSaved(t, w.admin.Client().WithoutRedirects().PostJSON(path, body))

	// 23:30 on Sun 20/12 in São Paulo: the hearing day is 20/12, not the UTC 21/12; 10 business days back, never later.
	got := storedDeadlines(t, w)[0]
	if got.Title != "Desinteresse na autocomposição (Art. 334 §5º CPC)" || got.FatalDeadline.String() >= "2026-12-20" {
		t.Fatalf("stored %q fatal %s", got.Title, got.FatalDeadline)
	}
	wantLog(t, w, "deadline.created", got.ID)
	if courtLogs(t, w.firm, "Hearing", hearing.ID)["hearing.deadline_created"]["rule"] != "art_334_5" {
		t.Fatal("the hearing did not log the deadline")
	}
}

func TestHearingDeadlinesRefuseTheWrongTypeAndCancelledHearings(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	client := tests.JSON(w.admin.Client())
	body := map[string]any{"rule": "art_477_caput", "title": "Laudo", "soft_offset_days": 0}
	conciliation := w.firm.Hearing(w.kase.ID)
	client.PostJSON(fmt.Sprintf("%s/%d/prazos", hearingsPath, conciliation.ID), body).
		AssertInvalidMessage("rule", "Este prazo não se aplica a este tipo de audiência.")
	cancelled := w.firm.Hearing(w.kase.ID, func(h *models.Hearing) { h.HearingType, h.Status = "instruction", "cancelled" })
	client.PostJSON(fmt.Sprintf("%s/%d/prazos", hearingsPath, cancelled.ID), body).
		AssertInvalidMessage("rule", "A audiência foi cancelada: não há prazo a contar dela.")
}
