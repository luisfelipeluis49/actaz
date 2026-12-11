package feature_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/tests"
)

// The hearing, expert-examination and review items belong to LAW modules, but
// the board renders them; this pins the contract their ports rely on
// (Rust tests/hearings.rs and tests/publication_reviews.rs).
type agendaEvents struct {
	hearing, cancelled, exam, concluded, deadline, review int64
	staff                                                 *tests.Member
}

func newAgendaEvents(t *testing.T, firm *tests.Firm) agendaEvents {
	staff := firm.Staff()
	caseA := firm.AgendaCase(func(c *tests.AgendaCase) { c.Title = "Ação de indenização" })
	at := agendaUTC(t, "2026-12-01T17:00:00Z")
	due := agendaDayPtr(t, "2026-12-05")
	deadline := firm.AgendaDeadline(caseA.ID, agendaDay(t, "2026-12-01"), agendaDay(t, "2026-12-03"), nil)

	return agendaEvents{
		hearing:   firm.AgendaHearing(caseA.ID, &staff.User.ID, agendaUTC(t, "2026-12-04T02:30:00Z"), "scheduled"),
		cancelled: firm.AgendaHearing(caseA.ID, nil, agendaUTC(t, "2026-12-02T13:00:00Z"), "cancelled"),
		exam:      firm.AgendaExamination(caseA.ID, &at, due, "appointed"),
		concluded: firm.AgendaExamination(caseA.ID, nil, due, "concluded"),
		deadline:  deadline.ID, review: firm.AgendaPendingReview(deadline.ID), staff: staff,
	}
}

func TestHearingsExaminationsAndReviewsAppearOnTheAgenda(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	ev := newAgendaEvents(t, firm)
	client := ev.staff.Client()

	week := agendaProp(t, client.Get("/erp/juridico/agenda?view=week&week=2026-12-03"), "items")
	agendaWantHearing(t, week, ev.hearing)
	list := agendaProp(t, client.Get("/erp/juridico/agenda?view=list&from=2026-12-01&to=2026-12-07"), "items")
	agendaWantIDs(t, agendaIDs(list, "hearing"), ev.hearing)
	agendaWantIDs(t, agendaIDs(list, "expert_examination"), ev.exam, ev.exam)
	agendaNeither(t, agendaIDs(list, "hearing"), ev.cancelled, "hearings")
	agendaNeither(t, agendaIDs(list, "expert_examination"), ev.concluded, "examinations")
	agendaWantReview(t, list, ev.deadline, ev.review)
	agendaWantSorted(t, list)
}

func agendaWantHearing(t testing.TB, items []map[string]any, id int64) {
	t.Helper()

	for _, item := range items {
		if item["kind"] == "hearing" && item["id"] == float64(id) && item["date"] == "2026-12-03" && item["start_time"] == "23:30" &&
			item["title"] == "Audiência de conciliação/mediação" && item["case_title"] == "Ação de indenização" && item["end_time"] == nil {
			return
		}
	}
	t.Fatalf("the hearing is not on its São Paulo day with its pt-BR title: %v", items)
}

func agendaWantReview(t testing.TB, items []map[string]any, deadline, review int64) {
	t.Helper()

	for _, item := range items {
		if item["kind"] == "deadline" && item["id"] == float64(deadline) && item["publication_review_id"] == float64(review) {
			return
		}
	}
	t.Fatalf("the deadline does not carry its pending review: %v", items)
}
