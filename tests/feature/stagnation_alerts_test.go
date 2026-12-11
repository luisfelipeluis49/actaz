package feature_test

import (
	"net/url"
	"slices"
	"strconv"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

const alertsPath = "/erp/juridico/processos-parados"

// stagnationFixture is firm A with a lawyer, a viewer, an admin, and alerts on a case of the lawyer, a case of the
// admin and a sealed case; firm B has one alert of its own.
type stagnationFixture struct {
	firmA, firmB                    *tests.Firm
	admin, adminB, lawyer, viewer   *tests.Member
	mine, other, sealed, foreign    models.StagnationAlert
	caseMine, caseOther, caseSealed models.LegalCase
}

func stagnationAlert(t testing.TB, firm *tests.Firm, c models.LegalCase, days int32) models.StagnationAlert {
	t.Helper()

	row := models.StagnationAlert{
		FirmID: firm.Model.ID, LegalCaseID: c.ID, ResponsibleUserID: c.ResponsibleUserID,
		LastMovementOn: day(t, "2026-01-05"), DaysWithoutMovement: days, ThresholdDays: 60,
	}

	return *tests.Insert(t, firm.Client, &row)
}

func newStagnationFixture(t testing.TB) stagnationFixture {
	t.Helper()

	a, b := tests.TwoFirms(t)
	fx := stagnationFixture{firmA: a, firmB: b, admin: a.Admin(), adminB: b.Admin(), lawyer: a.UserWith("law.cases.view"), viewer: a.UserWith("law.cases.view")}
	fx.addCases(t)
	caseB := b.Case()
	fx.mine, fx.other = stagnationAlert(t, a, fx.caseMine, 75), stagnationAlert(t, a, fx.caseOther, 90)
	fx.sealed, fx.foreign = stagnationAlert(t, a, fx.caseSealed, 80), stagnationAlert(t, b, caseB, 100)

	return fx
}

// addCases creates the lawyer's case, the admin's case and a sealed case of the lawyer.
func (fx *stagnationFixture) addCases(t testing.TB) {
	t.Helper()

	area := func(slug string) func(*models.LegalCase) { return func(c *models.LegalCase) { c.PracticeArea = &slug } }
	fx.caseMine = fx.firmA.Case(area("direito-do-trabalho"), func(c *models.LegalCase) {
		c.Title, c.ResponsibleUserID = "Ação de cobrança parada", &fx.lawyer.User.ID
	})
	fx.caseOther = fx.firmA.Case(area("direito-tributario"), func(c *models.LegalCase) {
		c.Title, c.ResponsibleUserID = "Ação revisional parada", &fx.admin.User.ID
	})
	fx.caseSealed = fx.firmA.SealedCase(fx.admin, func(c *models.LegalCase) {
		c.Title, c.ResponsibleUserID = "Divórcio litigioso sigiloso", &fx.lawyer.User.ID
	})
}

type listedAlert struct {
	ID         int64  `json:"id"`
	CaseTitle  string `json:"case_title"`
	CanDismiss bool   `json:"can_dismiss"`
}

func listed(t testing.TB, res *webtest.Response) []listedAlert {
	t.Helper()

	return res.Prop[[]listedAlert]("alerts.data")
}

func idsOfAlerts(rows []listedAlert) []int64 {
	ids := make([]int64, 0, len(rows))
	for _, row := range rows {
		ids = append(ids, row.ID)
	}

	return ids
}

func wantIDs(t testing.TB, got []listedAlert, want ...int64) {
	t.Helper()

	if ids := idsOfAlerts(got); !slices.Equal(ids, want) {
		t.Errorf("alerts %v, want %v", ids, want)
	}
}

func dismissPath(a models.StagnationAlert) string {
	return alertsPath + "/" + strconv.FormatInt(a.ID, 10) + "/descarte"
}

func TestThePageNeedsLoginAndLawCasesView(t *testing.T) {
	t.Parallel()

	fx := newStagnationFixture(t)
	outsider := fx.firmA.UserWith("agenda.view")

	tests.AssertUnauthenticated(t, fx.firmA.Client.Get(alertsPath))
	tests.AssertForbidden(t, outsider.Client().Get(alertsPath))
}

func TestMineListsTheUsersAlertsAndAllListsEveryVisibleOne(t *testing.T) {
	t.Parallel()

	fx := newStagnationFixture(t)

	// The sealed case's responsible lawyer was put on its allow-list when it was sealed.
	res := fx.lawyer.Client().Get(alertsPath).AssertInertia("Erp/Law/Stagnation/Index").AssertProp("filters.scope", "mine").AssertProp("can_manage_rules", false)
	rows := listed(t, res)
	wantIDs(t, rows, fx.sealed.ID, fx.mine.ID)
	if rows[0].CaseTitle != "Divórcio litigioso sigiloso" || !rows[1].CanDismiss {
		t.Errorf("rows %+v", rows)
	}
	wantAllListed(t, fx)
}

func wantAllListed(t testing.TB, fx stagnationFixture) {
	t.Helper()

	all := fx.admin.Client().Get(alertsPath+"?scope=all").AssertProp("can_manage_rules", true)
	rows := listed(t, all)
	wantIDs(t, rows, fx.other.ID, fx.sealed.ID, fx.mine.ID)
	for _, row := range rows {
		if !row.CanDismiss {
			t.Errorf("admin cannot dismiss %d", row.ID)
		}
	}
	byArea := fx.admin.Client().Get(alertsPath + "?scope=all&practice_area=direito-tributario")
	wantIDs(t, listed(t, byArea), fx.other.ID)
}

func TestSealedCasesAndOtherFirmsAlertsAreNeverListed(t *testing.T) {
	t.Parallel()

	fx := newStagnationFixture(t)

	res := fx.viewer.Client().Get(alertsPath + "?scope=all")
	rows := listed(t, res)
	wantIDs(t, rows, fx.other.ID, fx.mine.ID)
	for _, row := range rows {
		if row.CanDismiss {
			t.Errorf("a viewer cannot dismiss %d", row.ID)
		}
	}
	tests.AssertNoLeak(t, res, "Divórcio")
	wantIDs(t, listed(t, fx.adminB.Client().Get(alertsPath+"?scope=all")), fx.foreign.ID)
}

func TestTheDashboardShowsTheUsersOpenAlerts(t *testing.T) {
	t.Parallel()

	fx := newStagnationFixture(t)
	noCases := fx.firmA.UserWith("agenda.view")

	res := fx.lawyer.Client().Get("/erp").AssertInertia("Erp/Dashboard").AssertProp("stagnation_alerts.open_count", 2)
	wantIDs(t, res.Prop[[]listedAlert]("stagnation_alerts.top"), fx.sealed.ID, fx.mine.ID)
	fx.viewer.Client().Get("/erp").AssertProp("stagnation_alerts.open_count", 0)
	noCases.Client().Get("/erp").AssertOK().AssertProp("stagnation_alerts", nil)
}

func storedAlert(t testing.TB, firm *tests.Firm, id int64) models.StagnationAlert {
	t.Helper()

	row, err := model.Find[models.StagnationAlert](firm.Client.Context(), id)
	if err != nil {
		t.Fatal(err)
	}

	return row
}

func TestTheResponsibleLawyerDismissesWithAReasonAndSnooze(t *testing.T) {
	t.Parallel()

	fx := newStagnationFixture(t)
	client := tests.FreezeAt(t, fx.lawyer.Client(), "2026-06-30 15:00").WithoutRedirects()

	client.Post(dismissPath(fx.mine), url.Values{"reason": {""}, "dismissed_until": {""}}).AssertInvalidMessage("reason", "Informe o motivo do descarte.")
	client.Post(dismissPath(fx.mine), url.Values{"reason": {"Aguardando sentença"}, "dismissed_until": {"2026-06-30"}}).
		AssertInvalidMessage("dismissed_until", "A data de retorno deve ser posterior a hoje.")
	client.Post(dismissPath(fx.mine), url.Values{"reason": {"  Aguardando sentença  "}, "dismissed_until": {"2026-08-01"}}).AssertFound()

	wantDismissed(t, fx, storedAlert(t, fx.firmA, fx.mine.ID))
	// A second dismissal is a validation error, not a 500.
	client.Post(dismissPath(fx.mine), url.Values{"reason": {"De novo"}}).AssertInvalidMessage("reason", "Este alerta já foi descartado ou resolvido.")
}

func wantDismissed(t testing.TB, fx stagnationFixture, a models.StagnationAlert) {
	t.Helper()

	if a.Status != "dismissed" || a.DismissedByID == nil || *a.DismissedByID != fx.lawyer.User.ID || a.DismissedAt == nil {
		t.Errorf("alert %+v", a)
	}
	if a.DismissedReason == nil || *a.DismissedReason != "Aguardando sentença" || a.DismissedUntil == nil || a.DismissedUntil.String() != "2026-08-01" {
		t.Errorf("reason/until %v %v", a.DismissedReason, a.DismissedUntil)
	}
	wantDismissalLog(t, fx, a)
}

func wantDismissalLog(t testing.TB, fx stagnationFixture, a models.StagnationAlert) {
	t.Helper()

	type logged struct {
		UserID int64  `db:"user_id"`
		Case   int64  `db:"case_id"`
		Text   string `db:"text"`
	}
	rows, err := db.Select[logged](fx.firmA.Client.Context(), `SELECT user_id, (metadata->>'legal_case_id')::bigint AS case_id, metadata::text AS text
		FROM activity_log WHERE action = 'stagnation_alert.dismissed' AND subject_id = ?`, a.ID)
	if err != nil || len(rows) != 1 {
		t.Fatalf("dismissal log: %v (%d rows)", err, len(rows))
	}
	if rows[0].UserID != fx.lawyer.User.ID || rows[0].Case != fx.caseMine.ID || strings.Contains(rows[0].Text, "Aguardando") {
		t.Errorf("log %+v: the reason stays out of the log", rows[0])
	}
}

func TestDismissingNeedsManageOrBeingResponsible(t *testing.T) {
	t.Parallel()

	fx := newStagnationFixture(t)

	// The viewer neither manages cases nor is responsible for the case.
	tests.AssertForbidden(t, fx.viewer.Client().Post(dismissPath(fx.mine), url.Values{"reason": {"Sem motivo"}}))
	// The lawyer is not responsible for the admin's case and cannot manage cases.
	tests.AssertForbidden(t, fx.lawyer.Client().Post(dismissPath(fx.other), url.Values{"reason": {"Sem motivo"}}))
	// `law.cases.manage` may dismiss any alert it can see.
	fx.admin.Client().WithoutRedirects().Post(dismissPath(fx.mine), url.Values{"reason": {"Revisado pelo sócio"}}).AssertFound()

	if got := storedAlert(t, fx.firmA, fx.other.ID).Status; got != "open" {
		t.Errorf("other alert %q", got)
	}
	if got := storedAlert(t, fx.firmA, fx.mine.ID).Status; got != "dismissed" {
		t.Errorf("mine alert %q", got)
	}
}

func TestOtherFirmsAndSealedAlertsReturn404(t *testing.T) {
	t.Parallel()

	fx := newStagnationFixture(t)
	manager := fx.firmA.UserWith("law.cases.view", "law.cases.manage")
	form := url.Values{"reason": {"Tentativa"}}

	fx.admin.Client().Post(dismissPath(fx.foreign), form).AssertNotFound()
	manager.Client().Post(dismissPath(fx.sealed), form).AssertNotFound()

	if got := storedAlert(t, fx.firmB, fx.foreign.ID).Status; got != "open" {
		t.Errorf("foreign alert %q", got)
	}
	if got := storedAlert(t, fx.firmA, fx.sealed.ID).Status; got != "open" {
		t.Errorf("sealed alert %q", got)
	}
}
