package feature_test

import (
	"strconv"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

// registered is the instant the knowledge cases of the stall tests were registered: 06/01/2025.
const registered = "2025-01-06T15:00:00Z"

func stallURL(c models.LegalCase) string {
	return "/erp/juridico/cases/" + strconv.FormatInt(c.ID, 10) + "/prazos-legais-paralisacao"
}

// stallFirm is a firm without thresholds of its own: statutory alerts do not depend on them (#31).
func stallFirm(t testing.TB) *tests.Firm {
	t.Helper()

	return tests.NewFirm(t)
}

func registeredCase(t testing.TB, firm *tests.Firm, change func(*models.LegalCase)) models.LegalCase {
	t.Helper()

	row := firm.Case(change)
	at := instant(t, registered)
	if _, err := db.Exec(firm.Client.Context(), "UPDATE legal_cases SET created_at = ?, updated_at = ? WHERE id = ?", at, at, row.ID); err != nil {
		t.Fatal(err)
	}
	row.CreatedAt, row.UpdatedAt = at, at

	return row
}

func knowledgeCase(t testing.TB, firm *tests.Firm, title string) models.LegalCase {
	t.Helper()

	phase := "knowledge"

	return registeredCase(t, firm, func(c *models.LegalCase) { c.Title, c.Phase = title, &phase })
}

func enforcementCase(t testing.TB, firm *tests.Firm, kind, milestone, status string) models.LegalCase {
	t.Helper()

	phase, opened, on := "enforcement", day(t, "2024-02-01"), day(t, milestone)

	return registeredCase(t, firm, func(c *models.LegalCase) {
		c.Title, c.Status, c.Phase, c.EnforcementKind = "Execução fiscal de teste", status, &phase, &kind
		c.UnsuccessfulAttemptKnownOn, c.OpenedOn = &on, &opened
	})
}

func openAlerts(t testing.TB, firm *tests.Firm, caseID int64) []models.StagnationAlert {
	t.Helper()

	var open []models.StagnationAlert
	for _, a := range alertsFor(t, firm, caseID) {
		if a.Status == "open" {
			open = append(open, a)
		}
	}

	return open
}

// wantKinds checks the (kind, stage) of the case's open alerts.
func wantKinds(t testing.TB, got []models.StagnationAlert, want ...string) {
	t.Helper()

	var kinds []string
	for _, a := range got {
		stage := ""
		if a.Stage != nil {
			stage = *a.Stage
		}
		kinds = append(kinds, a.Kind+":"+stage)
	}
	if len(kinds) != len(want) {
		t.Fatalf("alerts %v, want %v", kinds, want)
	}
	for i := range want {
		if kinds[i] != want[i] {
			t.Errorf("alerts %v, want %v", kinds, want)
		}
	}
}

func TestArt485IiAlertsAt300Then365DaysWithoutAFirmRule(t *testing.T) {
	t.Parallel()

	firm := stallFirm(t)
	row := knowledgeCase(t, firm, "Ação parada")

	// Last movement: 06/01/2025 (its registration). 300 days later is 02/11/2025; 365 days is 06/01/2026.
	sweepAt(t, firm, "2025-11-01T18:00:00Z")
	wantKinds(t, openAlerts(t, firm, row.ID))
	sweepAt(t, firm, "2025-11-02T18:00:00Z")
	alerts := openAlerts(t, firm, row.ID)
	wantKinds(t, alerts, "cpc_485_ii:300")
	if alerts[0].LegalDate == nil || alerts[0].LegalDate.String() != "2026-01-06" || alerts[0].LastMovementOn.String() != "2025-01-06" {
		t.Errorf("alert %+v", alerts[0])
	}
	wantNextStage(t, firm, row)
}

func wantNextStage(t testing.TB, firm *tests.Firm, before models.LegalCase) {
	t.Helper()

	if again := sweepAt(t, firm, "2025-11-02T19:00:00Z"); again.Opened != 0 || again.Resolved != 0 {
		t.Errorf("not idempotent: %+v", again)
	}
	sweepAt(t, firm, "2026-01-06T18:00:00Z")
	wantKinds(t, openAlerts(t, firm, before.ID), "cpc_485_ii:365")
	n, err := db.SelectOne[int](firm.Client.Context(), "SELECT count(*) FROM stagnation_alerts WHERE legal_case_id = ? AND status = 'resolved'", before.ID)
	if err != nil || n != 1 {
		t.Errorf("resolved alerts %d (%v): the 300-day alert is resolved as next_stage", n, err)
	}
	// Alerts never change the case.
	fresh := reloadCase(t, firm, before.ID)
	if fresh.Status != "active" || !fresh.UpdatedAt.Equal(before.UpdatedAt) {
		t.Errorf("case changed: status %q, updated %v", fresh.Status, fresh.UpdatedAt)
	}
}

func TestADismissalSilencesOnlyItsOwnStage(t *testing.T) {
	t.Parallel()

	firm := stallFirm(t)
	row := knowledgeCase(t, firm, "Ação parada")
	sweepAt(t, firm, "2025-11-02T18:00:00Z")
	updateAlert(t, firm, openAlerts(t, firm, row.ID)[0].ID, db.Values{"status": "dismissed", "dismissed_reason": "Aguardando perícia"})

	if report := sweepAt(t, firm, "2025-12-01T18:00:00Z"); report.Suppressed != 1 {
		t.Errorf("suppressed %d", report.Suppressed)
	}
	wantKinds(t, openAlerts(t, firm, row.ID))
	sweepAt(t, firm, "2026-01-06T18:00:00Z")
	wantKinds(t, openAlerts(t, firm, row.ID), "cpc_485_ii:365")
}

func setCaseColumns(t testing.TB, firm *tests.Firm, caseID int64, set string, args ...any) {
	t.Helper()

	if _, err := db.Exec(firm.Client.Context(), "UPDATE legal_cases SET "+set+" WHERE id = ?", append(args, caseID)...); err != nil {
		t.Fatal(err)
	}
}

func TestArt485IiiAlertsWhileAnActIsPendingOnThePlaintiff(t *testing.T) {
	t.Parallel()

	firm := stallFirm(t)
	row := knowledgeCase(t, firm, "Ação com diligência pendente")
	setCaseColumns(t, firm, row.ID, "plaintiff_pending_since = ?", day(t, "2025-03-01"))

	sweepAt(t, firm, "2025-03-21T18:00:00Z")
	wantKinds(t, openAlerts(t, firm, row.ID), "cpc_485_iii:20")
	sweepAt(t, firm, "2025-03-31T18:00:00Z")
	wantKinds(t, openAlerts(t, firm, row.ID), "cpc_485_iii:30")
	// The lawyer clears the pending act: the alert resolves.
	setCaseColumns(t, firm, row.ID, "plaintiff_pending_since = NULL")
	sweepAt(t, firm, "2025-04-01T18:00:00Z")
	wantKinds(t, openAlerts(t, firm, row.ID))
}

func TestEnforcementAlertsRunOnSuspendedAndArchivedCasesAndIgnoreMovement(t *testing.T) {
	t.Parallel()

	firm := stallFirm(t)
	// The issue's example: milestone 08/03/2027, end of suspension 08/03/2028, prescription 08/03/2033 (N = 5).
	suspended := enforcementCase(t, firm, "tax_enforcement", "2027-03-08", "suspended")
	archived := enforcementCase(t, firm, "tax_enforcement", "2027-03-08", "archived")
	closed := enforcementCase(t, firm, "tax_enforcement", "2027-03-08", "closed")

	sweepAt(t, firm, "2028-02-01T18:00:00Z")
	alerts := openAlerts(t, firm, suspended.ID)
	wantKinds(t, alerts, "enforcement_suspension:330")
	if alerts[0].LegalDate == nil || alerts[0].LegalDate.String() != "2028-03-08" {
		t.Errorf("legal date %v", alerts[0].LegalDate)
	}
	wantKinds(t, openAlerts(t, firm, archived.ID), "enforcement_suspension:330")
	wantKinds(t, openAlerts(t, firm, closed.ID))
	wantMovementIgnored(t, firm, suspended)
}

// wantMovementIgnored logs movement on the case (an edit): it does not end an enforcement alert.
func wantMovementIgnored(t testing.TB, firm *tests.Firm, suspended models.LegalCase) {
	t.Helper()

	logAt(t, firm, "legal_case.updated", "LegalCase", suspended.ID, "{}", "2028-02-15T15:00:00Z")
	sweepAt(t, firm, "2028-03-08T18:00:00Z")
	wantKinds(t, openAlerts(t, firm, suspended.ID), "enforcement_suspension:end")
	wantPrescription(t, firm, suspended)
}

func wantPrescription(t testing.TB, firm *tests.Firm, c models.LegalCase) {
	t.Helper()

	// 180 days before 08/03/2033 is 09/09/2032.
	sweepAt(t, firm, "2032-09-09T18:00:00Z")
	found := false
	for _, a := range openAlerts(t, firm, c.ID) {
		if a.Kind == "intercurrent_prescription" && a.Stage != nil && *a.Stage == "180" {
			found = a.LegalDate != nil && a.LegalDate.String() == "2033-03-08"
		}
	}
	if !found {
		t.Error("no 180-day prescription alert pointing at 2033-03-08")
	}
	if got := reloadCase(t, firm, c.ID).Status; got != "suspended" {
		t.Errorf("never touches the case, status %q", got)
	}
}

func TestArt921CasesStartedBeforeLei14195GetNoAlerts(t *testing.T) {
	t.Parallel()

	firm := stallFirm(t)
	row := enforcementCase(t, firm, "execution", "2027-03-08", "active")
	setCaseColumns(t, firm, row.ID, "opened_on = ?, prescription_years = 5", day(t, "2020-05-04"))

	sweepAt(t, firm, "2028-03-08T18:00:00Z")

	wantKinds(t, openAlerts(t, firm, row.ID))
	firm.Admin().Client().Get("/erp/juridico/cases/"+strconv.FormatInt(row.ID, 10)).AssertInertia("Erp/Law/Cases/Show").
		AssertProp("stall_periods.notes.0", "before_lei_14195").AssertProp("stall_periods.dates.suspension_end", "2028-03-08").
		AssertProp("stall_periods.dates.prescription", "2033-03-08")
}

func TestAlertLogsHoldNoCaseText(t *testing.T) {
	t.Parallel()

	firm := stallFirm(t)
	phase := "knowledge"
	row := firm.SealedCase(firm.Admin(), func(c *models.LegalCase) { c.Title, c.Phase = "Divórcio sigiloso de teste", &phase })
	setCaseColumns(t, firm, row.ID, "created_at = ?, updated_at = ?", instant(t, registered), instant(t, registered))

	sweepAt(t, firm, "2025-11-02T18:00:00Z")

	alerts := openAlerts(t, firm, row.ID)
	if len(alerts) != 1 {
		t.Fatalf("%d alerts", len(alerts))
	}
	text, err := db.SelectOne[string](firm.Client.Context(), "SELECT metadata::text FROM activity_log WHERE action = 'stagnation_alert.opened' AND subject_id = ?", alerts[0].ID)
	if err != nil || !strings.Contains(text, `"cpc_485_ii"`) || strings.Contains(text, "Divórcio") {
		t.Errorf("log %q (%v)", text, err)
	}
	wantNotListed(t, firm.UserWith("law.cases.view"), alerts[0].ID)
}

// wantNotListed checks that a member outside the sealed case's allow-list never sees the alert (#28).
func wantNotListed(t testing.TB, outsider *tests.Member, alertID int64) {
	t.Helper()

	for _, row := range listed(t, outsider.Client().Get(alertsPath+"?scope=all")) {
		if row.ID == alertID {
			t.Error("a sealed case's alert is listed to a member outside the allow-list")
		}
	}
}

func storedStall(t testing.TB, firm *tests.Firm, id int64) models.LegalCase {
	return reloadCase(t, firm, id)
}

func TestTheCasePageEditsTheFieldsAndItIsNotMovement(t *testing.T) {
	t.Parallel()

	firm := stallFirm(t)
	row := knowledgeCase(t, firm, "Execução de título")
	client := tests.JSON(tests.FreezeAt(t, firm.Admin().Client(), "2026-06-30 15:00")).WithoutRedirects()

	client.PutJSON(stallURL(row), map[string]any{"enforcement_kind": "execution", "unsuccessful_attempt_known_on": "2026-03-08",
		"prescription_years": 3, "plaintiff_pending_since": nil}).AssertFound()

	fresh := storedStall(t, firm, row.ID)
	if fresh.EnforcementKind == nil || *fresh.EnforcementKind != "execution" || fresh.UnsuccessfulAttemptKnownOn.String() != "2026-03-08" ||
		fresh.PrescriptionYears == nil || *fresh.PrescriptionYears != 3 || fresh.Status != "active" {
		t.Errorf("case %+v", fresh)
	}
	wantStallLog(t, firm, row.ID)
	// Recording the milestone is bookkeeping: the last movement is still the registration.
	wantDay(t, movementOf(t, firm, row.ID), "2025-01-06", "after the edit")
	wantDroppedWithoutKind(t, firm, client, row)
}

// wantDroppedWithoutKind checks that without an enforcement kind the milestone and N are dropped.
func wantDroppedWithoutKind(t testing.TB, firm *tests.Firm, client *laraveltest.Client, row models.LegalCase) {
	t.Helper()

	client.PutJSON(stallURL(row), map[string]any{"enforcement_kind": nil, "unsuccessful_attempt_known_on": "2026-03-08",
		"prescription_years": 3, "plaintiff_pending_since": "2026-06-01"}).AssertFound()
	fresh := storedStall(t, firm, row.ID)
	if fresh.UnsuccessfulAttemptKnownOn != nil || fresh.PrescriptionYears != nil || fresh.PlaintiffPendingSince == nil || fresh.PlaintiffPendingSince.String() != "2026-06-01" {
		t.Errorf("case %+v", fresh)
	}
}

func wantStallLog(t testing.TB, firm *tests.Firm, caseID int64) {
	t.Helper()

	first, err := db.SelectOne[string](firm.Client.Context(),
		"SELECT metadata->'fields'->>0 FROM activity_log WHERE action = 'legal_case.stall_periods_updated' AND subject_id = ?", caseID)
	if err != nil || first != "enforcement_kind" {
		t.Errorf("stall log %q (%v)", first, err)
	}
}

func TestValidationMessagesArePtBr(t *testing.T) {
	t.Parallel()

	firm := stallFirm(t)
	row := knowledgeCase(t, firm, "Ação")
	client := tests.JSON(tests.FreezeAt(t, firm.Admin().Client(), "2026-06-30 15:00"))

	client.PutJSON(stallURL(row), map[string]any{"enforcement_kind": "outra"}).AssertInvalidMessage("enforcement_kind", "Escolha um tipo de execução válido.")
	client.PutJSON(stallURL(row), map[string]any{"enforcement_kind": "execution", "unsuccessful_attempt_known_on": "2026-07-01"}).
		AssertInvalidMessage("unsuccessful_attempt_known_on", "A data não pode estar no futuro.")
	client.PutJSON(stallURL(row), map[string]any{"enforcement_kind": "execution", "prescription_years": 0}).
		AssertInvalidMessage("prescription_years", "O prazo de prescrição deve ser de pelo menos 1 ano.")
}

func TestEditingNeedsManageAndOtherFirmsGet404(t *testing.T) {
	t.Parallel()

	firm := stallFirm(t)
	row := knowledgeCase(t, firm, "Ação")
	body := map[string]any{"enforcement_kind": "execution"}
	outsider := firm.Another().Admin()

	tests.AssertForbidden(t, tests.JSON(firm.UserWith("law.cases.view").Client()).PutJSON(stallURL(row), body))
	tests.JSON(outsider.Client()).PutJSON(stallURL(row), body).AssertNotFound()

	if got := storedStall(t, firm, row.ID).EnforcementKind; got != nil {
		t.Errorf("enforcement kind %v", *got)
	}
}
