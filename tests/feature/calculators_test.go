package feature_test

import (
	"net/url"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/calculators"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/tests"
)

const calculatorsPage = "/erp/juridico/calculadoras"

func feeForm() url.Values { return url.Values{"base": {"10.000,00"}, "percent": {"20"}} }

func TestMembersWithThePermissionComputeAndOthersAreRefused(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, staff := firm.Admin().Client(), firm.Staff().Client()

	admin.Get(calculatorsPage).AssertOK()
	tests.AssertForbidden(t, staff.Get(calculatorsPage))
	tests.AssertForbidden(t, staff.Post(calculatorsPage+"/honorarios", feeForm()))

	got := admin.Post(calculatorsPage+"/honorarios", feeForm()).AssertOK()
	got.AssertProp("result.kind", "fee")
	got.AssertProp("result.data.fee", float64(200_000))
}

func TestInvalidInputGoesBackWithAValidationErrorNotAServerError(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	res := tests.JSON(firm.Admin().Client()).PostJSON(calculatorsPage+"/honorarios", map[string]any{"base": "abc", "percent": "20"})

	tests.AssertValidation422(t, res, "base")
}

// canIn reports whether the user holds the calculators permission in the firm.
func canIn(t *testing.T, firm *tests.Firm, userID int64) bool {
	t.Helper()

	member, err := tenancy.Resolve(firm.Client.Context(), userID, firm.Model.ID)
	if err != nil || member == nil {
		t.Fatalf("no membership in firm %d: %v", firm.Model.ID, err)
	}

	return member.Can(calculators.UsePermission)
}

func TestThePermissionIsScopedToTheFirmOfTheMembership(t *testing.T) {
	t.Parallel()

	home := tests.NewFirm(t)
	foreign := home.Another()
	staff, lawyer := home.Staff(), foreign.User(tests.AutonomousLawyer)

	if !canIn(t, foreign, lawyer.User.ID) {
		t.Error("the grant must hold in the firm that gave it")
	}
	if canIn(t, home, staff.User.ID) {
		t.Error("a collaborator has no calculator access at home")
	}
}
