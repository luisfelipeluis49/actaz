package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtcalendar"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestUnitEntriesApplyOnlyToThatUnitAndItsDescendants(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	ctx := w.firm.Client.Context()
	comarca, err := model.Query[models.CourtUnit]().WhereEq("external_code", "7066").First(ctx)
	if err != nil {
		t.Fatalf("seeded Comarca de São Paulo: %v", err)
	}
	foro := tests.Insert(t, w.firm.Client, &models.CourtUnit{CourtID: w.court.ID, ParentID: &comarca.ID, Kind: "foro_regional", Name: "Foro Regional I — Santana"})
	fields := tjspClosure(w.court.ID, "Fechamento da comarca")
	fields.Scope, fields.CourtUnitID = models.ScopeUnit, &comarca.ID
	if _, err := courtcalendar.CreateForFirm(ctx, w.firm.Model.ID, w.admin.User.ID, fields, models.OutageFields{}); err != nil {
		t.Fatal(err)
	}
	// Same scenario as proceduralDeadline: 29/09/2026 without the closure, 30/09/2026 with it (Art. 216 CPC).
	for ref, fatal := range map[string]string{"8.26": "2026-09-29", fmt.Sprintf("8.26/%d", comarca.ID): "2026-09-30", fmt.Sprintf("8.26/%d", foro.ID): "2026-09-30"} {
		wantFatal(t, w, ref, fatal)
	}
}

func wantFatal(t *testing.T, w calendarWorld, ref, want string) {
	t.Helper()

	court, _ := courtref.Parse(ref)
	req := deadlines.Request{
		Kind: deadlines.Procedural, TriggerKind: deadlines.Availability, TriggerDate: ymd(2026, 9, 4), Length: 15,
		Unit: deadlines.BusinessDays, Court: court, SoftOffsetDays: 2,
	}
	calc, err := deadlinecalc.CalculateOrInvalid(w.firm.Client.Context(), w.firm.Model.ID, req)
	if err != nil {
		t.Fatalf("%s: %v", ref, err)
	}
	wantDate(t, "fatal date at "+ref, calc.FatalDate, want)
}

func outageBody(courtID int64, minutes any, lateNight bool) map[string]any {
	body := holidayBody(courtID)
	for key, value := range map[string]any{
		"entry_type": "system_unavailability", "starts_on": "2026-09-29", "ends_on": "2026-09-29", "starts_time": "14:00",
		"ends_time": "14:45", "title": "eproc indisponível", "outage_daytime_minutes": minutes, "outage_late_night": lateNight,
		"outage_extension_granted": false,
	} {
		body[key] = value
	}

	return body
}

func TestOutageEntriesRecordTheirDetailsAndExtendOnlyWhenTheyQualify(t *testing.T) {
	t.Parallel()

	// #98 item 6 (Res. CNJ 185/2013 Art. 11). Deadline: fatal Tue 29/09/2026.
	w := newCalendarWorld(t)
	stored := w.proceduralDeadline(t)
	wantDate(t, "fatal date", stored.FatalDeadline, "2026-09-29")
	client := tests.JSON(w.admin.Client())
	// The minutes are required for an outage entry.
	tests.AssertValidation422(t, client.PostJSON(calendarPath, outageBody(w.court.ID, nil, false)), "outage_daytime_minutes")
	// 45 minutes at 14h on the end day: stored, but it does not qualify, so no recalculation is proposed.
	w.admin.Client().WithoutRedirects().PostJSON(calendarPath, outageBody(w.court.ID, 45, false)).AssertFound()
	wantReviews(t, w, stored.ID, 0)
	wantQualifyingRevision(t, w, stored)
}

func wantReviews(t testing.TB, w calendarWorld, deadlineID int64, want int) {
	t.Helper()

	got, err := model.Query[models.DeadlineReview]().WhereEq("deadline_id", deadlineID).Count(w.firm.Client.Context())
	if err != nil || got != want {
		t.Fatalf("reviews = %d, want %d: %v", got, want, err)
	}
}

func wantQualifyingRevision(t *testing.T, w calendarWorld, stored models.Deadline) {
	t.Helper()

	// Revised to add an outage between 23h and 24h: it qualifies, so a review proposes Wed 30/09/2026.
	entry := w.firmEntry(t)
	revised := outageBody(w.court.ID, 45, true)
	revised["change_reason"] = "Certidão de indisponibilidade 23h15–23h30"
	w.admin.Client().WithoutRedirects().PutJSON(fmt.Sprintf("%s/%d", calendarPath, entry.ID), revised).AssertFound()
	wantDate(t, "proposed fatal date", w.pendingReview(t, stored.ID).ProposedFatalDeadline, "2026-09-30")
	// Revoking copies the outage details into the new revision.
	current := w.firmEntry(t)
	w.admin.Client().WithoutRedirects().PostJSON(fmt.Sprintf("%s/%d/revogacao", calendarPath, current.ID), map[string]any{"reason": "Lançada em duplicidade"}).AssertFound()
	revoked := w.firmEntry(t)
	if *revoked.OutageDaytimeMinutes != 45 || !*revoked.OutageLateNight {
		t.Fatalf("revoked outage = %v / %v", *revoked.OutageDaytimeMinutes, *revoked.OutageLateNight)
	}
}
