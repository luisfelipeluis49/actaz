package feature_test

import (
	"context"
	"fmt"
	"strings"
	"testing"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/database/seeders"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/tests"
)

func globalEntries(t testing.TB, ctx context.Context) int {
	t.Helper()

	n, err := model.Query[models.CalendarEntry]().WhereRaw("firm_id IS NULL").Count(ctx)
	if err != nil {
		t.Fatal(err)
	}

	return n
}

// seedAgain runs the court calendar seeder a second time inside the test.
func seedAgain(t testing.TB, ctx context.Context) {
	t.Helper()

	for _, seeder := range seeders.All {
		if seeder.Name == "court-calendar" {
			if err := seeder.Run(ctx); err != nil {
				t.Fatal(err)
			}
		}
	}
}

func TestSeedingIsIdempotentAndGlobal(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	ctx := firm.Client.Context()
	before := globalEntries(t, ctx)
	seedAgain(t, ctx)
	if after := globalEntries(t, ctx); after != before {
		t.Fatalf("global entries %d after a second seeding, want %d", after, before)
	}
	wantSeededCalendar(t, firm)
}

func wantSeededCalendar(t *testing.T, firm *tests.Firm) {
	t.Helper()

	// TJSP, TRF3, TRT2, plus the STF and STJ (#104).
	if courts, _ := model.Query[models.Court]().Count(firm.Client.Context()); courts != 5 {
		t.Fatalf("courts = %d, want 5", courts)
	}
	// Prov. CSM 2.813/2025: Data Magna 09/07/2026 is active global reference data.
	magna := seededEntry(t, firm, "tjsp-2026-data-magna")
	if magna.Status != models.EntryActive || magna.FirmID != nil || *magna.CourtID != seededCourt(t, firm, 8, 26).ID {
		t.Fatalf("data magna = %+v", magna)
	}
	// TRF3 20/04/2026 was a #25 suggestion; #97 confirmed it (Portaria CATRF3R nº 48/2025, Art. 2º): active.
	if trf3 := seededEntry(t, firm, "trf3-2026-04-20"); trf3.Status != models.EntryActive {
		t.Fatalf("trf3 = %s", trf3.Status)
	}
}

func TestANewDeadlineSkipsTheSeededTjspHolidays(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	ref, _ := courtref.Parse("8.26")
	// Availability Mon 06/07/2026 → publication Tue 07/07; Thu 09/07 Data Magna and Fri 10/07 suspensão do
	// expediente (Provimento CSM nº 2.813/2025, Art. 216 CPC) are skipped: 08 (1), 13 (2), 14 (3), 15 (4), Thu 16/07 (5).
	got := w.deadlineWith(t, ymd(2026, 7, 6), 5, ref)
	wantDate(t, "fatal date", got.FatalDeadline, "2026-07-16")
	magna := seededEntry(t, w.firm, "tjsp-2026-data-magna")
	for _, used := range got.Calculation.V.CalendarEntries {
		if used.EntryKey == magna.EntryKey && used.Revision == 1 {
			return
		}
	}
	t.Fatalf("the calculation does not cite the Data Magna entry: %+v", got.Calculation.V.CalendarEntries)
}

func TestARevokedEntryProducesAPendingReviewThatIsNeverAutoApplied(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	w.admin.Client().WithoutRedirects().PostJSON(calendarPath, holidayBody(w.court.ID)).AssertFound()
	stored := w.proceduralDeadline(t)
	wantDate(t, "fatal date with the closure", stored.FatalDeadline, "2026-09-30")
	entry := w.firmEntry(t)
	w.admin.Client().WithoutRedirects().PostJSON(fmt.Sprintf("%s/%d/revogacao", calendarPath, entry.ID), map[string]any{"reason": "Comunicado cancelado"}).AssertFound()

	// Revocation makes the correct date earlier (unsafe direction), yet nothing changes silently.
	wantDate(t, "fatal date after the revocation", w.deadline(t, stored.ID).FatalDeadline, "2026-09-30")
	wantRevocationReview(t, w, stored)
	wantReviewResolution(t, w, stored)
}

func wantRevocationReview(t *testing.T, w calendarWorld, stored models.Deadline) {
	t.Helper()

	review := w.pendingReview(t, stored.ID)
	wantDate(t, "previous fatal date", review.PreviousFatalDeadline, "2026-09-30")
	wantDate(t, "proposed fatal date", review.ProposedFatalDeadline, "2026-09-29")
	current := w.firmEntry(t)
	if current.Revision != 2 || current.Status != models.EntryRevoked || !strings.Contains(review.Reason, "revogada") {
		t.Fatalf("revision %d status %s reason %q", current.Revision, current.Status, review.Reason)
	}
	wantLog(t, w, "calendar_entry.revoked", current.ID)
	wantLog(t, w, "deadline.review_created", stored.ID)
}

func wantReviewResolution(t *testing.T, w calendarWorld, stored models.Deadline) {
	t.Helper()

	review := w.pendingReview(t, stored.ID)
	path := fmt.Sprintf("%s%d/aceite", reviewsPath, review.ID)
	// Accepting needs law.cases.manage, and another firm's review is invisible.
	tests.AssertForbidden(t, w.firm.Staff().Client().Post(path, nil))
	other := tests.NewFirm(t).Admin()
	other.Client().Post(path, nil).AssertNotFound()
	w.admin.Client().WithoutRedirects().Post(path, nil).AssertFound()
	wantDate(t, "fatal date once accepted", w.deadline(t, stored.ID).FatalDeadline, "2026-09-29")
	wantLog(t, w, "deadline.recalculation_accepted", stored.ID)
}

func TestANewEntryProposesALaterDateAndDismissalKeepsTheStoredOne(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	stored := w.proceduralDeadline(t)
	w.admin.Client().WithoutRedirects().PostJSON(calendarPath, holidayBody(w.court.ID)).AssertFound()

	wantDate(t, "stored fatal date", w.deadline(t, stored.ID).FatalDeadline, "2026-09-29")
	review := w.pendingReview(t, stored.ID)
	wantDate(t, "proposed fatal date", review.ProposedFatalDeadline, "2026-09-30")
	w.admin.Client().WithoutRedirects().Post(fmt.Sprintf("%s%d/descarte", reviewsPath, review.ID), nil).AssertFound()

	wantDate(t, "fatal date after dismissal", w.deadline(t, stored.ID).FatalDeadline, "2026-09-29")
	wantLog(t, w, "deadline.recalculation_dismissed", stored.ID)
}

func TestRevisingAnEntryKeepsTheOldRevision(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	w.admin.Client().WithoutRedirects().PostJSON(calendarPath, holidayBody(w.court.ID)).AssertFound()
	first := w.firmEntry(t)
	body := holidayBody(w.court.ID)
	body["starts_on"], body["ends_on"] = "2026-09-16", "2026-09-16"
	path := fmt.Sprintf("%s/%d", calendarPath, first.ID)
	tests.AssertValidation422(t, tests.JSON(w.admin.Client()).PutJSON(path, body), "change_reason")

	body["change_reason"] = "Data corrigida pelo comunicado"
	w.admin.Client().WithoutRedirects().PutJSON(path, body).AssertFound()
	wantRevised(t, w, first)
}

func wantRevised(t *testing.T, w calendarWorld, first models.CalendarEntry) {
	t.Helper()

	current := w.firmEntry(t)
	if current.Revision != 2 || current.EntryKey != first.EntryKey || current.StartsOn.String() != "2026-09-16" {
		t.Fatalf("current revision = %+v", current)
	}
	old, err := model.Query[models.CalendarEntry]().WhereEq("id", first.ID).First(w.firm.Client.Context())
	if err != nil || old.IsCurrent || old.StartsOn.String() != "2026-09-15" {
		t.Fatalf("old revision = %+v: %v", old, err)
	}
	wantLog(t, w, "calendar_entry.revised", current.ID)
}
