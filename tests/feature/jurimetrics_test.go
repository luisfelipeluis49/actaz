package feature_test

import (
	"strconv"
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

const (
	jurimetricsPath  = "/erp/juridico/jurimetria"
	jurimetricsArea  = "direito-do-trabalho"
	jurimetricsCourt = "TRT-2"
	jurimetricsRange = "de=2026-01&ate=2026-12"
)

// outcomeCase is a case of the area and court of the tests, closed with a recorded outcome when outcome is not empty.
func outcomeCase(t testing.TB, firm *tests.Firm, responsible int64, outcome string, sealed bool) models.LegalCase {
	t.Helper()

	area, court, opened, at := jurimetricsArea, jurimetricsCourt, day(t, "2026-01-01"), day(t, "2026-03-01")
	change := func(c *models.LegalCase) {
		c.ResponsibleUserID, c.PracticeArea, c.Court, c.OpenedOn, c.Status = &responsible, &area, &court, &opened, "active"
		if outcome != "" {
			c.Status, c.Outcome, c.OutcomeAt = "closed", &outcome, &at
		}
	}
	if sealed {
		return firm.SealedCase(firm.Admin(), change)
	}

	return firm.Case(change)
}

type jurimetricsOverview struct {
	Total *struct {
		N           int64 `json:"n"`
		Settlements int64 `json:"settlements"`
	} `json:"total"`
	Distribution []map[string]any `json:"distribution"`
	Dimensions   []struct {
		Groups []struct {
			N int64 `json:"n"`
		} `json:"groups"`
	} `json:"dimensions"`
}

func TestJurimetricsPageNeedsJurimetriaVer(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)

	tests.AssertUnauthenticated(t, firm.Client.Get(jurimetricsPath))
	firm.Admin().Client().Get(jurimetricsPath + "?de=2026-01&ate=2026-12").AssertOK().AssertInertia("Erp/Law/Jurimetria/Index")
	tests.AssertForbidden(t, firm.Staff().Client().Get(jurimetricsPath))
	tests.AssertForbidden(t, firm.UserWith("law.cases.view").Client().Get(jurimetricsPath))
}

// TestSealedCasesTheViewerCannotSeeChangeNoCount: five closed cases make a group the admin sees. With one of them
// sealed, a lawyer who cannot see it counts four and sees nothing at all: no total, no group, no hint of a fifth case.
func TestSealedCasesTheViewerCannotSeeChangeNoCount(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, lawyer := firm.Admin(), firm.UserWith("law.cases.view", "jurimetria.ver")
	for range 4 {
		outcomeCase(t, firm, admin.User.ID, "procedente", false)
	}
	outcomeCase(t, firm, admin.User.ID, "improcedente", true)

	seen := admin.Client().Get(jurimetricsPath + "?" + jurimetricsRange).AssertOK().Prop[jurimetricsOverview]("overview")
	if seen.Total == nil || seen.Total.N != 5 || len(seen.Dimensions[0].Groups) != 1 || seen.Dimensions[0].Groups[0].N != 5 {
		t.Errorf("admin overview %+v", seen)
	}
	blind := lawyer.Client().Get(jurimetricsPath + "?" + jurimetricsRange).AssertOK().Prop[jurimetricsOverview]("overview")
	if blind.Total != nil || len(blind.Distribution) != 0 || len(blind.Dimensions[0].Groups) != 0 {
		t.Errorf("lawyer overview %+v", blind)
	}
}

func TestOtherFirmsOutcomesNeverCount(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, other := firm.Admin(), firm.Another()
	for range 6 {
		outcomeCase(t, other, admin.User.ID, "procedente", false)
	}
	for range 5 {
		outcomeCase(t, firm, admin.User.ID, "acordo", false)
	}

	got := admin.Client().Get(jurimetricsPath + "?" + jurimetricsRange).AssertOK().Prop[jurimetricsOverview]("overview")

	if got.Total == nil || got.Total.N != 5 || got.Total.Settlements != 5 {
		t.Errorf("overview %+v", got)
	}
}

type estimateProp struct {
	Estimate *struct {
		Sample    int64  `json:"sample"`
		SuccessBP int64  `json:"success_bp"`
		Basis     string `json:"basis"`
	} `json:"estimate"`
}

func TestEstimateNeedsTenSimilarCasesAndHidesUnseenCases(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, lawyer := firm.Admin(), firm.UserWith("law.cases.view", "jurimetria.ver")
	target, sealedOpen := outcomeCase(t, firm, admin.User.ID, "", false), outcomeCase(t, firm, admin.User.ID, "", true)
	path := jurimetricsPath + "?" + jurimetricsRange + "&processo=" + strconv.FormatInt(target.ID, 10)
	for range 9 {
		outcomeCase(t, firm, admin.User.ID, "procedente", false)
	}

	if got := admin.Client().Get(path).AssertOK().Prop[estimateProp]("estimate"); got.Estimate != nil {
		t.Errorf("nine similar cases must give no estimate, got %+v", got.Estimate)
	}
	outcomeCase(t, firm, admin.User.ID, "improcedente", false)
	wantTenCasesEstimate(t, admin, path)
	wantEstimateRefusals(t, firm, admin, lawyer, sealedOpen)
}

func wantTenCasesEstimate(t testing.TB, admin *tests.Member, path string) {
	t.Helper()

	got := admin.Client().Get(path).AssertOK().Prop[estimateProp]("estimate")
	if got.Estimate == nil || got.Estimate.Sample != 10 || got.Estimate.SuccessBP != 9000 || got.Estimate.Basis != "area_court" {
		t.Errorf("estimate %+v", got.Estimate)
	}
}

func wantEstimateRefusals(t testing.TB, firm *tests.Firm, admin, lawyer *tests.Member, sealedOpen models.LegalCase) {
	t.Helper()

	// A sealed open case the lawyer cannot see is a 404, like a missing one.
	lawyer.Client().Get(jurimetricsPath + "?processo=" + strconv.FormatInt(sealedOpen.ID, 10)).AssertNotFound()
	lawyer.Client().Get(jurimetricsPath + "?processo=9999999").AssertNotFound()
	// Closed cases are not estimated.
	closed := outcomeCase(t, firm, admin.User.ID, "acordo", false)
	admin.Client().WithoutRedirects().Get(jurimetricsPath + "?processo=" + strconv.FormatInt(closed.ID, 10)).AssertFound()
}

func TestEstimateForAnotherFirmsCaseIsNotFound(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()
	foreign := outcomeCase(t, firm.Another(), admin.User.ID, "", false)

	admin.Client().Get(jurimetricsPath + "?processo=" + strconv.FormatInt(foreign.ID, 10)).AssertNotFound()
}
