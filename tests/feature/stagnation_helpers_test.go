package feature_test

import (
	"fmt"
	"slices"
	"strings"
	"testing"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/stagnation"
	"github.com/luisfelipeluis49/actaz/tests"
)

// now is "now" for the sweep tests: 15:00 in São Paulo on 30/06/2026.
const (
	stagnationNow = "2026-06-30T18:00:00Z"
	// caseCreated is long before, so a case's own creation is never the latest movement unless a test says so.
	caseCreated = "2026-01-05T15:00:00Z"
)

func instant(t testing.TB, text string) time.Time {
	t.Helper()

	at, err := time.Parse(time.RFC3339, text)
	if err != nil {
		t.Fatalf("instant %q: %v", text, err)
	}

	return at
}

func day(t testing.TB, text string) date.Date {
	t.Helper()

	d, err := date.Parse(text)
	if err != nil {
		t.Fatalf("day %q: %v", text, err)
	}

	return d
}

// insertRow inserts one row with the given columns, for tables whose module is not ported yet.
func insertRow(t testing.TB, firm *tests.Firm, table string, values map[string]any) {
	t.Helper()

	columns := make([]string, 0, len(values))
	for column := range values {
		columns = append(columns, column)
	}
	slices.Sort(columns)
	args := make([]any, 0, len(columns))
	for _, column := range columns {
		args = append(args, values[column])
	}
	query := fmt.Sprintf("INSERT INTO %s (%s) VALUES (%s)", table, strings.Join(columns, ", "), strings.TrimSuffix(strings.Repeat("?, ", len(columns)), ", "))
	if _, err := db.Exec(firm.Client.Context(), query, args...); err != nil {
		t.Fatalf("insert into %s: %v", table, err)
	}
}

// oldCase is an active case registered on 05/01/2026.
func oldCase(t testing.TB, firm *tests.Firm, area string) models.LegalCase {
	t.Helper()

	row := firm.Case(func(c *models.LegalCase) {
		if area != "" {
			c.PracticeArea = &area
		}
	})
	created := instant(t, caseCreated)
	if _, err := db.Exec(firm.Client.Context(), "UPDATE legal_cases SET created_at = ?, updated_at = ? WHERE id = ?", created, created, row.ID); err != nil {
		t.Fatal(err)
	}

	return row
}

// logAt writes an activity row dated at, as the application would have written it then.
func logAt(t testing.TB, firm *tests.Firm, action, subjectType string, subjectID int64, metadata, at string) {
	t.Helper()

	insertRow(t, firm, "activity_log", map[string]any{
		"firm_id": firm.Model.ID, "action": action, "subject_type": subjectType, "subject_id": subjectID,
		"metadata": metadata, "created_at": instant(t, at),
	})
}

// caseMovedOn is an old case whose last movement is a São Paulo date (an activity at 15:00 UTC).
func caseMovedOn(t testing.TB, firm *tests.Firm, area, on string) models.LegalCase {
	t.Helper()

	row := oldCase(t, firm, area)
	logAt(t, firm, "legal_case.updated", "LegalCase", row.ID, "{}", on+"T15:00:00Z")

	return row
}

// firmRule is a stagnation threshold of the firm; an empty area is the firm default.
func firmRule(t testing.TB, firm *tests.Firm, area string, days int32) models.StagnationRule {
	t.Helper()

	row := models.StagnationRule{FirmID: firm.Model.ID, Days: days}
	if area != "" {
		row.PracticeArea = &area
	}

	return *tests.Insert(t, firm.Client, &row)
}

// sweepAt runs the daily sweep at an instant.
func sweepAt(t testing.TB, firm *tests.Firm, at string) stagnation.Report {
	t.Helper()

	report, err := stagnation.Sweep(firm.Client.Context(), instant(t, at))
	if err != nil {
		t.Fatalf("sweep: %v", err)
	}

	return report
}

func alertsFor(t testing.TB, firm *tests.Firm, caseID int64) []models.StagnationAlert {
	t.Helper()

	rows, err := model.Query[models.StagnationAlert]().WhereEq("legal_case_id", caseID).OrderBy("id").Get(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return rows
}

func movementOf(t testing.TB, firm *tests.Firm, caseID int64) *date.Date {
	t.Helper()

	got, err := stagnation.LastMovementOn(firm.Client.Context(), firm.Model.ID, caseID, instant(t, stagnationNow))
	if err != nil {
		t.Fatal(err)
	}

	return got
}

func wantDay(t testing.TB, got *date.Date, want, label string) {
	t.Helper()

	if want == "" {
		if got != nil {
			t.Errorf("%s: movement %v, want none", label, *got)
		}

		return
	}
	if got == nil || got.String() != want {
		t.Errorf("%s: movement %v, want %s", label, got, want)
	}
}

// updateAlert changes an alert's columns directly, as the dismissal handler would have.
func updateAlert(t testing.TB, firm *tests.Firm, id int64, values db.Values) {
	t.Helper()

	alert, err := model.Find[models.StagnationAlert](firm.Client.Context(), id)
	if err != nil {
		t.Fatal(err)
	}
	if err := model.Update(firm.Client.Context(), &alert, values); err != nil {
		t.Fatal(err)
	}
}
