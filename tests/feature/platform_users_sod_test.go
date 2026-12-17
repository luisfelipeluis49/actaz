package feature_test

import (
	"fmt"
	"strings"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/sod"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestSodRulesOverridesAndProfileSaveWarning(t *testing.T) {
	t.Parallel()

	mine, theirs := tests.TwoFirms(t)
	admin, lawyer := mine.Admin(), mine.Lawyer()

	assertProfileWarning(t, mine, admin, lawyer)
	assertSodEnforcement(t, mine, admin, lawyer)

	foreign := theirs.Admin().Membership
	tests.JSON(admin.Client()).PostJSON(fmt.Sprintf("/adm/users/%d/suspender", foreign.ID), suspendForm(foreign.Revision, "Cross firm")).
		AssertNotFound()
	mine.Staff().Client().Get("/adm/users/revisao-acessos").AssertForbidden()
}

func assertProfileWarning(t *testing.T, firm *tests.Firm, admin, lawyer *tests.Member) {
	t.Helper()

	adminProfile := profileIDOf(t, firm, tests.Administrator)
	path := fmt.Sprintf("/adm/users/%d", lawyer.Membership.ID)

	page := admin.Client().Patch(path, profileForm(adminProfile, lawyer.Membership.Revision)).AssertOK()
	if status := page.Prop[string]("status"); !strings.Contains(status, "Aviso de segregação de funções (SoD)") {
		t.Fatalf("status flash = %q", status)
	}

	admin.Client().Patch(path, profileForm(adminProfile, lawyer.Membership.Revision)).AssertInvalid("member")
}

func assertSodEnforcement(t *testing.T, firm *tests.Firm, admin, lawyer *tests.Member) {
	t.Helper()

	ctx := firm.Client.Context()
	for _, spec := range sod.Specs() {
		err := sod.Enforce(ctx, firm.Model.ID, admin.User.ID, &admin.User.ID, spec.Rule(), "TestSubject", 1)
		if err == nil {
			t.Fatalf("rule %s should refuse the same user", spec.Key)
		}
		fatal2(t, sod.Enforce(ctx, firm.Model.ID, admin.User.ID, &lawyer.User.ID, spec.Rule(), "TestSubject", 1))
	}

	relaxAndRestore(t, firm, admin)
}

func relaxAndRestore(t *testing.T, firm *tests.Firm, admin *tests.Member) {
	t.Helper()

	ctx := firm.Client.Context()
	rule := sod.Rule{Key: "finance_title_settle", Refusal: "Segregação de funções: quem cadastrou o título financeiro não pode efetuar a baixa."}
	admin.Client().Post("/adm/users/sod-overrides", relaxForm("finance_title_settle")).AssertRedirect("/adm/users")

	fatal2(t, sod.Enforce(ctx, firm.Model.ID, admin.User.ID, &admin.User.ID, rule, "FinanceTitle", 99))
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"firm_id": firm.Model.ID, "action": "sod.override_used", "subject_id": 99})

	admin.Client().Delete("/adm/users/sod-overrides/finance_title_settle").AssertRedirect("/adm/users")
	if err := sod.Enforce(ctx, firm.Model.ID, admin.User.ID, &admin.User.ID, rule, "FinanceTitle", 100); err == nil {
		t.Fatal("a restored rule must refuse again")
	}
}

func TestSodAdministrationHasAKnownRuleKey(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin().Client()

	admin.Post("/adm/users/sod-overrides", relaxForm("nao_existe")).AssertNotFound()
	admin.Delete("/adm/users/sod-overrides/nao_existe").AssertNotFound()
}
