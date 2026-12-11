package feature_test

import (
	"fmt"
	"net/url"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func outcomePath(id int64) string { return fmt.Sprintf("%s%d/desfecho", casePath, id) }

func outcomeForm(revision, outcome, at string) url.Values {
	return url.Values{"revision": {revision}, "outcome": {outcome}, "outcome_at": {at}}
}

type storedOutcome struct {
	Outcome  *string `db:"outcome"`
	At       *string `db:"outcome_at"`
	Amount   *int64  `db:"outcome_amount_cents"`
	Revision int64   `db:"revision"`
}

func outcomeOf(t testing.TB, firm *tests.Firm, id int64) storedOutcome {
	t.Helper()

	rows, err := db.Select[storedOutcome](firm.Client.Context(),
		"SELECT outcome, outcome_at::text AS outcome_at, outcome_amount_cents, revision FROM legal_cases WHERE id = ?", id)
	if err != nil || len(rows) != 1 {
		t.Fatalf("stored outcome: %v", err)
	}

	return rows[0]
}

func TestOutcomeEditNeedsCaseEditPermission(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := firm.Case()

	tests.AssertForbidden(t, firm.Staff().Client().Put(outcomePath(row.ID), outcomeForm("1", "procedente", "2026-02-01")))
	if outcomeOf(t, firm, row.ID).Outcome != nil {
		t.Error("a forbidden edit must not save")
	}
}

func TestOutcomeIsSavedWithRevisionAndActivityWithoutValues(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := firm.Case()
	admin := firm.Admin().Client().WithoutRedirects()
	form := outcomeForm("1", "acordo", "2026-02-01")
	form.Set("outcome_amount", "1.500,50")

	admin.Put(outcomePath(row.ID), form).AssertFound()
	saved := outcomeOf(t, firm, row.ID)
	if *saved.Outcome != "acordo" || *saved.At != "2026-02-01" || *saved.Amount != 150_050 || saved.Revision != 2 {
		t.Errorf("saved outcome %+v", saved)
	}
	wantOutcomeLogWithoutValues(t, firm, row.ID)
	wantUnchanged(t, firm, row.ID, admin.Put(outcomePath(row.ID), withRevision(form, "2")))
	wantCleared(t, firm, row.ID, admin.Put(outcomePath(row.ID), outcomeForm("2", "", "2026-02-01")))
}

func wantOutcomeLogWithoutValues(t testing.TB, firm *tests.Firm, id int64) {
	t.Helper()

	logs, err := db.Select[logRow](firm.Client.Context(),
		"SELECT metadata::text AS metadata FROM activity_log WHERE subject_id = ? AND action = 'legal_case.outcome_updated'", id)
	if err != nil || len(logs) != 1 || !strings.Contains(logs[0].Metadata, "outcome") ||
		strings.Contains(logs[0].Metadata, "acordo") || strings.Contains(logs[0].Metadata, "150") {
		t.Fatalf("the log names fields, never values: %v %v", logs, err)
	}
}

func withRevision(form url.Values, revision string) url.Values {
	form.Set("revision", revision)

	return form
}

// wantUnchanged: saving the same values changes nothing and bumps no revision.
func wantUnchanged(t testing.TB, firm *tests.Firm, id int64, res *webtest.Response) {
	t.Helper()

	res.AssertFound()
	if outcomeOf(t, firm, id).Revision != 2 {
		t.Error("saving the same values must not bump the revision")
	}
}

func wantCleared(t testing.TB, firm *tests.Firm, id int64, res *webtest.Response) {
	t.Helper()

	res.AssertFound()
	cleared := outcomeOf(t, firm, id)
	if cleared.Outcome != nil || cleared.At != nil || cleared.Amount != nil || cleared.Revision != 3 {
		t.Errorf("a blank outcome clears it with its date and amount: %+v", cleared)
	}
}

func TestAStaleTabIsRefusedWith409(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := firm.Case()
	admin := firm.Admin().Client().WithoutRedirects()

	admin.Put(outcomePath(row.ID), outcomeForm("1", "procedente", "2026-02-01")).AssertFound()
	admin.Put(outcomePath(row.ID), outcomeForm("1", "improcedente", "2026-02-02")).AssertStatus(409)
	if saved := outcomeOf(t, firm, row.ID); *saved.Outcome != "procedente" || saved.Revision != 2 {
		t.Errorf("the stale write must not apply: %+v", saved)
	}
}

func TestOutcomeInputIsValidated(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := firm.Case()
	admin := firm.Admin().Client().WithoutRedirects()
	one := outcomePath(row.ID)

	admin.Put(one, outcomeForm("1", "procedente", "")).AssertInvalidMessage("outcome_at", "Informe a data do desfecho.")
	admin.Put(one, outcomeForm("1", "vitoria", "2026-02-01")).AssertInvalid("outcome")
	admin.Put(one, outcomeForm("1", "procedente", "2999-01-01")).AssertInvalid("outcome_at")
	bad := outcomeForm("1", "acordo", "2026-02-01")
	bad.Set("outcome_amount", "abc")
	admin.Put(one, bad).AssertInvalid("outcome_amount")
	if outcomeOf(t, firm, row.ID).Outcome != nil {
		t.Error("an invalid form must not save")
	}
}

func TestOutcomeEditHidesSealedAndForeignCases(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	sealed := secretCase(home, home.Admin())
	foreign := other.Case(func(c *models.LegalCase) { c.Title = "Alheio" })
	form := outcomeForm("1", "procedente", "2026-02-01")

	home.Lawyer().Client().Put(outcomePath(sealed.ID), form).AssertNotFound()
	home.Admin().Client().Put(outcomePath(foreign.ID), form).AssertNotFound()
	home.Admin().Client().Put(outcomePath(9_999_999), form).AssertNotFound()
	if outcomeOf(t, home, sealed.ID).Outcome != nil || outcomeOf(t, other, foreign.ID).Outcome != nil {
		t.Error("a hidden case must not change")
	}
}
