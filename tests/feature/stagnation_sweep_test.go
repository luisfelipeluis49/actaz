package feature_test

import (
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/stagnation"
	"github.com/luisfelipeluis49/actaz/tests"
)

func wantAlerts(t testing.TB, got []models.StagnationAlert, n int, label string) {
	t.Helper()

	if len(got) != n {
		t.Fatalf("%s: %d alerts, want %d", label, len(got), n)
	}
}

func TestTheFirmDefaultAlertsFromTheThresholdDayOn(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	firmRule(t, firm, "", 60)
	// Default 60 days. 30/06 minus 60 days is 01/05; 02/05 is only 59 days.
	exactly, oneShort := caseMovedOn(t, firm, "", "2026-05-01"), caseMovedOn(t, firm, "", "2026-05-02")

	if report := sweepAt(t, firm, stagnationNow); report.Opened != 1 {
		t.Errorf("opened %d, want 1", report.Opened)
	}
	alerts := alertsFor(t, firm, exactly.ID)
	wantAlerts(t, alerts, 1, "exactly")
	a := alerts[0]
	if a.Status != "open" || a.FirmID != firm.Model.ID || a.LastMovementOn != day(t, "2026-05-01") || a.DaysWithoutMovement != 60 || a.ThresholdDays != 60 {
		t.Errorf("alert %+v", a)
	}
	wantAlerts(t, alertsFor(t, firm, oneShort.ID), 0, "one day short")
}

func TestAPracticeAreaOverrideBeatsTheFirmDefault(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	firmRule(t, firm, "", 60)
	firmRule(t, firm, "direito-do-trabalho", 30)
	firmRule(t, firm, "direito-tributario", 90)
	labour := caseMovedOn(t, firm, "direito-do-trabalho", "2026-05-31")
	tax := caseMovedOn(t, firm, "direito-tributario", "2026-04-02")
	consumer := caseMovedOn(t, firm, "direito-do-consumidor", "2026-05-01")

	sweepAt(t, firm, stagnationNow)

	wantThreshold(t, firm, labour.ID, 30, "30-day override: 30 days without movement")
	wantAlerts(t, alertsFor(t, firm, tax.ID), 0, "90-day override: only 89 days")
	wantThreshold(t, firm, consumer.ID, 60, "no override: firm default")
}

func wantThreshold(t testing.TB, firm *tests.Firm, caseID int64, threshold int32, label string) {
	t.Helper()

	got := alertsFor(t, firm, caseID)
	wantAlerts(t, got, 1, label)
	if got[0].ThresholdDays != threshold {
		t.Errorf("%s: threshold %d, want %d", label, got[0].ThresholdDays, threshold)
	}
}

func TestWithoutAnyRuleAFirmGetsNoAlerts(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := caseMovedOn(t, firm, "", "2025-01-01")

	sweepAt(t, firm, stagnationNow)

	wantAlerts(t, alertsFor(t, firm, row.ID), 0, "no rules")
}

func TestOnlyActiveCasesAlert(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	firmRule(t, firm, "", 60)
	row := caseMovedOn(t, firm, "", "2026-01-10")
	setStatus(t, firm, row.ID, "suspended")

	sweepAt(t, firm, stagnationNow)

	wantAlerts(t, alertsFor(t, firm, row.ID), 0, "suspended case")
}

func setStatus(t testing.TB, firm *tests.Firm, caseID int64, status string) {
	t.Helper()

	if _, err := db.Exec(firm.Client.Context(), "UPDATE legal_cases SET status = ? WHERE id = ?", status, caseID); err != nil {
		t.Fatal(err)
	}
}

func TestTheJobIsIdempotentAndKeepsItsAlertOpen(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	firmRule(t, firm, "", 60)
	lawyer := firm.Lawyer()
	row := caseMovedOn(t, firm, "", "2026-05-01")
	setCaseColumns(t, firm, row.ID, "responsible_user_id = ?", lawyer.User.ID)

	sweepAt(t, firm, stagnationNow)
	sweepAt(t, firm, stagnationNow)

	alerts := alertsFor(t, firm, row.ID)
	wantAlerts(t, alerts, 1, "one open alert per case")
	if alerts[0].ResponsibleUserID == nil || *alerts[0].ResponsibleUserID != lawyer.User.ID {
		t.Errorf("responsible %v", alerts[0].ResponsibleUserID)
	}
	wantRefreshedNextDay(t, firm, row)
}

// wantRefreshedNextDay checks that the next day the alert stays open and only its day count moves: its own log is
// not movement.
func wantRefreshedNextDay(t testing.TB, firm *tests.Firm, row models.LegalCase) {
	t.Helper()

	if report := sweepAt(t, firm, "2026-07-01T18:00:00Z"); report != (stagnation.Report{Refreshed: 1}) {
		t.Errorf("report %+v", report)
	}
	alerts := alertsFor(t, firm, row.ID)
	wantAlerts(t, alerts, 1, "after the refresh")
	if alerts[0].Status != "open" || alerts[0].DaysWithoutMovement != 61 {
		t.Errorf("alert %+v", alerts[0])
	}
	if n := activityCount(t, firm, "stagnation_alert.opened", alerts[0].ID); n != 1 {
		t.Errorf("opened logged %d times", n)
	}
	if got := reloadCase(t, firm, row.ID); got.Status != "active" {
		t.Errorf("an alert never changes the case, status %q", got.Status)
	}
}

func reloadCase(t testing.TB, firm *tests.Firm, id int64) models.LegalCase {
	t.Helper()

	row, err := model.Find[models.LegalCase](firm.Client.Context(), id)
	if err != nil {
		t.Fatal(err)
	}

	return row
}

func activityCount(t testing.TB, firm *tests.Firm, action string, subjectID int64) int {
	t.Helper()

	n, err := db.SelectOne[int](firm.Client.Context(), "SELECT count(*) FROM activity_log WHERE action = ? AND subject_id = ?", action, subjectID)
	if err != nil {
		t.Fatal(err)
	}

	return n
}

func TestMovementResolvesTheOpenAlert(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	firmRule(t, firm, "", 60)
	row := caseMovedOn(t, firm, "", "2026-05-01")
	sweepAt(t, firm, stagnationNow)
	at := instant(t, "2026-07-01T13:00:00Z")
	insertRow(t, firm, "tasks", map[string]any{"firm_id": firm.Model.ID, "legal_case_id": row.ID, "area": "law", "title": "t", "status": "todo", "created_at": at, "updated_at": at})

	report := sweepAt(t, firm, "2026-07-01T18:00:00Z")

	alerts := alertsFor(t, firm, row.ID)
	wantAlerts(t, alerts, 1, "after the movement")
	if report.Resolved != 1 || report.Opened != 0 || alerts[0].Status != "resolved" || alerts[0].ResolvedAt == nil {
		t.Errorf("report %+v, alert %+v", report, alerts[0])
	}
	wantResolution(t, firm, alerts[0].ID, row.ID, "movement")
}

func wantResolution(t testing.TB, firm *tests.Firm, alertID, caseID int64, reason string) {
	t.Helper()

	type meta struct {
		Reason      string `db:"reason"`
		LegalCaseID int64  `db:"case_id"`
	}
	rows, err := db.Select[meta](firm.Client.Context(), `SELECT metadata->>'reason' AS reason, (metadata->>'legal_case_id')::bigint AS case_id
		FROM activity_log WHERE action = 'stagnation_alert.resolved' AND subject_id = ?`, alertID)
	if err != nil || len(rows) != 1 {
		t.Fatalf("resolution log: %v (%d rows)", err, len(rows))
	}
	if rows[0].Reason != reason || rows[0].LegalCaseID != caseID {
		t.Errorf("resolution log %+v, want %s for case %d", rows[0], reason, caseID)
	}
}

func TestClosingTheCaseOrRaisingTheThresholdResolvesTheAlert(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	rule := firmRule(t, firm, "", 60)
	closed, raised := caseMovedOn(t, firm, "", "2026-04-01"), caseMovedOn(t, firm, "", "2026-04-01")
	sweepAt(t, firm, stagnationNow)

	// Closing the case is itself logged as movement in the app; here only the status changes.
	setStatus(t, firm, closed.ID, "closed")
	setRuleDays(t, firm, rule.ID, 365)
	sweepAt(t, firm, stagnationNow)

	for label, id := range map[string]int64{"closed": closed.ID, "raised": raised.ID} {
		if got := alertsFor(t, firm, id)[0].Status; got != "resolved" {
			t.Errorf("%s: status %q", label, got)
		}
	}
}

func TestADismissedAlertDoesNotComeBackUntilMovement(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	firmRule(t, firm, "", 60)
	row := caseMovedOn(t, firm, "", "2026-05-01")
	sweepAt(t, firm, stagnationNow)
	updateAlert(t, firm, alertsFor(t, firm, row.ID)[0].ID, db.Values{"status": "dismissed", "dismissed_reason": "Aguardando sentença"})

	if report := sweepAt(t, firm, "2026-08-30T18:00:00Z"); report.Suppressed != 1 {
		t.Errorf("suppressed %d", report.Suppressed)
	}
	wantAlerts(t, alertsFor(t, firm, row.ID), 1, "still only the dismissed alert")
	wantNewAlertAfterMovement(t, firm, row)
}

// wantNewAlertAfterMovement moves the case on 01/09, then lets 60 more days pass without any: a new alert opens.
func wantNewAlertAfterMovement(t testing.TB, firm *tests.Firm, row models.LegalCase) {
	t.Helper()

	logAt(t, firm, "legal_case.updated", "LegalCase", row.ID, "{}", "2026-09-01T15:00:00Z")
	sweepAt(t, firm, "2026-09-02T18:00:00Z")
	wantAlerts(t, alertsFor(t, firm, row.ID), 1, "just after the movement")
	sweepAt(t, firm, "2026-10-31T18:00:00Z")
	alerts := alertsFor(t, firm, row.ID)
	wantAlerts(t, alerts, 2, "a new alert")
	if alerts[0].Status != "dismissed" || alerts[1].Status != "open" || alerts[1].LastMovementOn != day(t, "2026-09-01") {
		t.Errorf("history %+v", alerts)
	}
}

func TestASnoozedAlertComesBackWhenTheSnoozeEnds(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	firmRule(t, firm, "", 60)
	row := caseMovedOn(t, firm, "", "2026-05-01")
	sweepAt(t, firm, stagnationNow)
	until := day(t, "2026-08-01")
	updateAlert(t, firm, alertsFor(t, firm, row.ID)[0].ID, db.Values{"status": "dismissed", "dismissed_reason": "Rever em agosto", "dismissed_until": until})

	sweepAt(t, firm, "2026-07-31T18:00:00Z")
	wantAlerts(t, alertsFor(t, firm, row.ID), 1, "snoozed until 01/08")
	sweepAt(t, firm, "2026-08-01T18:00:00Z")

	alerts := alertsFor(t, firm, row.ID)
	wantAlerts(t, alerts, 2, "after the snooze")
	if alerts[1].Status != "open" || alerts[1].DaysWithoutMovement != 92 {
		t.Errorf("alert %+v", alerts[1])
	}
}

func setRuleDays(t testing.TB, firm *tests.Firm, id int64, days int32) {
	t.Helper()

	if _, err := db.Exec(firm.Client.Context(), "UPDATE stagnation_rules SET days = ? WHERE id = ?", days, id); err != nil {
		t.Fatal(err)
	}
}
