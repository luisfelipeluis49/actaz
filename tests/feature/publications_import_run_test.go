package feature_test

import (
	"strings"
	"testing"
	"time"

	"go.laravel.com/httpclienttest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/config"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/publicationimport"
	"github.com/luisfelipeluis49/actaz/support/publications"
)

// keysWorld has one registration and one case that must be queried, and an
// inactive registration, a former member's and a closed case that must not.
func newKeysWorld(t *testing.T, w djenWorld) {
	t.Helper()

	admin := w.firm.Admin()
	admin.OAB("999001", "SP")
	inactive := admin.OAB("999556", "RJ")
	if err := model.Update(w.firm.Client.Context(), &inactive, map[string]any{"active": false}); err != nil {
		t.Fatal(err)
	}
	former := w.firm.Lawyer()
	former.OAB("999555", "MG")
	if err := model.Update(w.firm.Client.Context(), &former.Membership, map[string]any{"active": false}); err != nil {
		t.Fatal(err)
	}
	open, closed := pubCaseNumber, "0001234-32.2023.5.02.0001"
	w.firm.Case(func(c *models.LegalCase) { c.CaseNumber = &open; c.Title = "Ação de cobrança" })
	w.firm.Case(func(c *models.LegalCase) { c.CaseNumber = &closed; c.Status = "closed"; c.Title = "Processo encerrado" })
}

// mondayAt0315 is Monday 07/12/2026, 03:15 in São Paulo: OAB queries plus the
// weekly CNJ-number catch-up.
func mondayAt0315() time.Time { return time.Date(2026, 12, 7, 6, 15, 0, 0, time.UTC) }

func TestTheImportIsOnByDefaultAndQueriesOnlyTheFirmsKeys(t *testing.T) {
	t.Parallel()
	w := newDJENWorld(t)
	newKeysWorld(t, w)
	w.http.Respond(djenAPI, httpclienttest.JSON(djenPage(t)).WithHeader("x-ratelimit-remaining", "19"))

	_, ran, err := publicationimport.Run(w.firm.Client.Context(), config.Djen{ImportEnabled: true}, w.source, mondayAt0315())

	if err != nil || !ran {
		t.Fatalf("ran = %v, %v", ran, err)
	}
	w.http.AssertSent(func(r *httpclienttest.Request) bool { return containsAll(r.URL, "numeroOab=999001", "ufOab=SP") })
	w.http.AssertSent(func(r *httpclienttest.Request) bool {
		return strings.Contains(r.URL, "numeroProcesso=10001233520248260100")
	})
	w.http.AssertNotSent(func(r *httpclienttest.Request) bool {
		return containsAny(r.URL, "999555", "999556", "siglaTribunal", "/caderno", "00012343220235020001")
	})
	wantOnlyOwnItemsStored(t, w)
}

func containsAny(s string, parts ...string) bool {
	for _, p := range parts {
		if strings.Contains(s, p) {
			return true
		}
	}

	return false
}

// The fixture's third item names neither the firm's lawyers nor its cases:
// discarded without a record.
func wantOnlyOwnItemsStored(t *testing.T, w djenWorld) {
	t.Helper()

	if storedPub(t, w.firm, "900000003") != nil {
		t.Error("an item matching nothing must leave no record")
	}
	if storedPub(t, w.firm, "900000001") == nil {
		t.Error("the matching item must be stored")
	}
}

func TestTheImportCanStillBeTurnedOff(t *testing.T) {
	t.Parallel()
	w := newDJENWorld(t)

	_, ran, err := publicationimport.Run(w.firm.Client.Context(), config.Djen{ImportEnabled: false}, w.source, mondayAt0315())

	if err != nil || ran {
		t.Fatalf("ran = %v, %v", ran, err)
	}
	w.http.AssertNothingSent()
}

func TestTheImportRunsOnlyInTheThreeOClockHourInSaoPaulo(t *testing.T) {
	t.Parallel()

	for at, want := range map[time.Time]bool{
		time.Date(2026, 12, 3, 6, 15, 0, 0, time.UTC): true,
		time.Date(2026, 12, 3, 7, 15, 0, 0, time.UTC): false,
		time.Date(2026, 12, 3, 5, 59, 0, 0, time.UTC): false,
	} {
		if got := publicationimport.IsImportHour(at); got != want {
			t.Errorf("IsImportHour(%s) = %v, want %v", at, got, want)
		}
	}
	var _ publications.Source = (*publications.DJEN)(nil)
}
