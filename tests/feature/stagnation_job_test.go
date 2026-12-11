package feature_test

import (
	"maps"
	"strconv"
	"testing"
	"time"

	"github.com/luisfelipeluis49/actaz/tests"
)

func TestACaseWithoutAnythingElseMovedWhenItWasRegistered(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := oldCase(t, firm, "")

	wantDay(t, movementOf(t, firm, row.ID), "2026-01-05", "registered")
}

// sourceRow inserts a row of table linked to the case: the base columns, overridden by extra.
func sourceRow(t testing.TB, firm *tests.Firm, table string, base, extra map[string]any) func(int64) {
	return func(id int64) {
		values := map[string]any{"firm_id": firm.Model.ID, "legal_case_id": id}
		maps.Copy(values, base)
		maps.Copy(values, extra)
		insertRow(t, firm, table, values)
	}
}

// stamps are the created_at and updated_at columns at one instant.
func stamps(at time.Time) map[string]any { return map[string]any{"created_at": at, "updated_at": at} }

// deadlineSources are the deadline sources: created, completed and cancelled (#91).
func deadlineSources(t testing.TB, firm *tests.Firm, at, old time.Time) map[string]func(int64) {
	t.Helper()

	deadline := func(extra map[string]any) func(int64) {
		base := map[string]any{"kind": "x", "title": "t", "soft_deadline": "2026-12-01", "fatal_deadline": "2026-12-02", "created_at": old, "updated_at": old}
		return sourceRow(t, firm, "deadlines", base, extra)
	}

	return map[string]func(int64){
		"deadline created": deadline(stamps(at)), "deadline completed": deadline(map[string]any{"completed_at": at}),
		"deadline cancelled (#91)": deadline(map[string]any{"cancelled_at": at}),
	}
}

// agendaSources are the task and appointment sources.
func agendaSources(t testing.TB, firm *tests.Firm, at, old time.Time) map[string]func(int64) {
	t.Helper()

	task := func(extra map[string]any) func(int64) {
		return sourceRow(t, firm, "tasks", map[string]any{"area": "law", "title": "t", "status": "todo", "created_at": old, "updated_at": old}, extra)
	}
	appointment := func(extra map[string]any) func(int64) {
		base := map[string]any{"area": "law", "title": "t", "starts_at": instant(t, "2026-01-06T15:00:00Z"), "ends_at": instant(t, "2026-01-06T16:00:00Z"),
			"created_at": old, "updated_at": old}
		return sourceRow(t, firm, "appointments", base, extra)
	}

	return map[string]func(int64){
		"task created": task(stamps(at)), "task completed": task(map[string]any{"status": "done", "completed_at": at}),
		"appointment created": appointment(stamps(at)), "appointment held (ended)": appointment(map[string]any{"ends_at": at}),
	}
}

// courtSources are the hearing, expert examination and publication sources.
func courtSources(t testing.TB, firm *tests.Firm, at, old time.Time) map[string]func(int64) {
	t.Helper()

	hearing := func(extra map[string]any) func(int64) {
		base := map[string]any{"hearing_type": "instrucao", "mode": "presencial", "starts_at": instant(t, "2026-01-07T15:00:00Z"), "created_at": old, "updated_at": old}
		return sourceRow(t, firm, "hearings", base, extra)
	}
	expert := func(extra map[string]any) func(int64) {
		return sourceRow(t, firm, "expert_examinations", map[string]any{"expert_name": "Perito", "created_at": old, "updated_at": old}, extra)
	}
	publication := map[string]any{"source": "djen", "tribunal": "TJSP", "availability_date": "2026-03-10", "raw_text": "x", "raw_payload": "{}",
		"status": "matched", "first_seen_at": old, "last_seen_at": old, "source_id": tests.Unique("p"), "content_sha256": tests.Unique("h")}

	return map[string]func(int64){
		"hearing created or updated": hearing(stamps(at)), "hearing held": hearing(map[string]any{"starts_at": at, "status": "held"}),
		"expert examination created or updated": expert(stamps(at)), "expert examination held": expert(map[string]any{"examination_at": at}),
		"publication availability date": sourceRow(t, firm, "publications", publication, nil),
	}
}

// activitySources are the activity-log sources: about the case, and with the case id in the metadata.
func activitySources(t testing.TB, firm *tests.Firm) map[string]func(int64) {
	t.Helper()

	return map[string]func(int64){
		"activity about the case": func(id int64) { logAt(t, firm, "legal_case.updated", "LegalCase", id, "{}", "2026-03-10T15:00:00Z") },
		"activity with legal_case_id metadata": func(id int64) {
			logAt(t, firm, "publication.linked", "Publication", 999_999, fmt1("legal_case_id", id), "2026-03-10T15:00:00Z")
		},
	}
}

func TestEverySourceCountsAsMovement(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	at, old := instant(t, "2026-03-10T15:00:00Z"), instant(t, caseCreated)
	sources := map[string]func(int64){}
	for _, group := range []map[string]func(int64){deadlineSources(t, firm, at, old), agendaSources(t, firm, at, old), courtSources(t, firm, at, old), activitySources(t, firm)} {
		maps.Copy(sources, group)
	}
	for name, insert := range sources {
		row := oldCase(t, firm, "")
		insert(row.ID)
		wantDay(t, movementOf(t, firm, row.ID), "2026-03-10", name)
	}
}

func TestFutureMomentsAndOwnAlertLogsAreNotMovement(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := oldCase(t, firm, "")
	old := instant(t, caseCreated)
	// A hearing scheduled for July and an appointment that has not ended yet: not movement before they happen.
	insertRow(t, firm, "hearings", map[string]any{"firm_id": firm.Model.ID, "legal_case_id": row.ID, "hearing_type": "x", "mode": "presencial",
		"starts_at": instant(t, "2026-07-20T15:00:00Z"), "status": "held", "created_at": old, "updated_at": old})
	insertRow(t, firm, "appointments", map[string]any{"firm_id": firm.Model.ID, "legal_case_id": row.ID, "area": "law", "title": "t",
		"starts_at": instant(t, "2026-07-21T15:00:00Z"), "ends_at": instant(t, "2026-07-21T16:00:00Z"), "created_at": old, "updated_at": old})
	// The alert module's own logs carry the case id but are not movement.
	logAt(t, firm, "stagnation_alert.dismissed", "StagnationAlert", 1, fmt1("legal_case_id", row.ID), "2026-06-29T15:00:00Z")
	// Another firm's activity about the same id is never read.
	other := firm.Another()
	logAt(t, other, "legal_case.updated", "LegalCase", row.ID, "{}", "2026-06-29T15:00:00Z")

	wantDay(t, movementOf(t, firm, row.ID), "2026-01-05", "firm")
	wantDay(t, movementOf(t, other, row.ID), "", "other firm")
}

func TestMovementDatesAreSaoPauloDates(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := oldCase(t, firm, "")
	// 01:30 UTC on 11/03 is still 22:30 on 10/03 in São Paulo (UTC-3).
	logAt(t, firm, "legal_case.updated", "LegalCase", row.ID, "{}", "2026-03-11T01:30:00Z")

	wantDay(t, movementOf(t, firm, row.ID), "2026-03-10", "São Paulo date")
}

func fmt1(key string, id int64) string {
	return `{"` + key + `": ` + itoa(id) + `}`
}

func itoa(n int64) string { return strconv.FormatInt(n, 10) }
