package feature_test

import (
	"fmt"
	"net/url"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/tests"
)

func strictPath(id int64) string { return fmt.Sprintf("%s%d/sigilo-estrito", casePath, id) }

func strictOf(t testing.TB, firm *tests.Firm, id int64) bool {
	t.Helper()

	return caseWith(t, firm, fmt.Sprintf("id = %d", id)).StrictSeal
}

func TestSealingMakesACaseStrictByDefault(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := firm.Case()
	if err := legalcase.Seal(firm.Client.Context(), &row, firm.Admin().User.ID); err != nil {
		t.Fatal(err)
	}

	if !strictOf(t, firm, row.ID) {
		t.Error("a newly sealed case is strict")
	}
}

func TestOnlySomeoneOnTheAllowListMayTurnStrictSecrecyOn(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, lawyer, associate := firm.Admin(), firm.Lawyer(), firm.Supervised()
	row := secretCase(firm, admin, func(c *models.LegalCase) { c.ResponsibleUserID = &lawyer.User.ID })
	if err := legalcase.AddInitialMembers(firm.Client.Context(), &row, admin.User.ID); err != nil {
		t.Fatal(err)
	}
	wantStrictFlow(t, firm, row, lawyer, associate)
}

func wantStrictFlow(t testing.TB, firm *tests.Firm, row models.LegalCase, lawyer, associate *tests.Member) {
	t.Helper()

	path := strictPath(row.ID)
	// Someone who cannot see the case gets 404, as for any sealed case.
	res := associate.Client().Put(path, url.Values{"strict": {"1"}})
	wantNoSealedText(t, string(res.Body))
	res.AssertNotFound()
	// The responsible lawyer on the list may switch it, without law.cases.sealed.manage.
	lawyer.Client().WithoutRedirects().Put(path, url.Values{"strict": {"0"}}).AssertFound()
	if strictOf(t, firm, row.ID) {
		t.Error("the lawyer must be able to turn strict secrecy off")
	}
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "legal_case.strict_seal_disabled", "subject_id": row.ID, "user_id": lawyer.User.ID})
	tests.JSON(lawyer.Client().WithoutRedirects()).PutJSON(path, map[string]any{"strict": true}).AssertFound()
	if !strictOf(t, firm, row.ID) {
		t.Error("a JSON boolean, as the panel sends it, must turn it on")
	}
}

func TestAnUnsealedCaseHasNoStrictSetting(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := firm.Case()

	firm.Admin().Client().Put(strictPath(row.ID), url.Values{"strict": {"1"}}).AssertNotFound()
	if strictOf(t, firm, row.ID) {
		t.Error("an unsealed case cannot become strict")
	}
}

func TestOtherFirmsNeverToggleAStrictCase(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	row := secretCase(home, home.Admin())

	other.Admin().Client().Put(strictPath(row.ID), url.Values{"strict": {"0"}}).AssertNotFound()
	if !strictOf(t, home, row.ID) {
		t.Error("another firm must not change the case")
	}
}

// partnerOf is a partner (law.cases.sealed.manage) without the all-cases key.
func partnerOf(firm *tests.Firm) *tests.Member {
	return firm.UserWith("law.cases.view", "law.cases.manage", "law.cases.sealed.manage")
}

func TestPartnersStillSeeSealedCasesThatAreNotStrict(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, partner := firm.Admin(), partnerOf(firm)
	row := secretCase(firm, admin)
	edit := fmt.Sprintf("%s%d/editar", casePath, row.ID)

	partner.Client().Get(edit).AssertNotFound()
	admin.Client().WithoutRedirects().Put(strictPath(row.ID), url.Values{"strict": {"0"}}).AssertFound()
	partner.Client().Get(edit).AssertOK()
	admin.Client().WithoutRedirects().Put(strictPath(row.ID), url.Values{"strict": {"1"}}).AssertFound()
	partner.Client().Get(edit).AssertNotFound()
}

func TestUnsealingTurnsStrictSecrecyOffAndLogsIt(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()
	row := secretCase(firm, admin)
	client := admin.Client().WithoutRedirects()
	path := dossierPath(row.ID)

	client.Post(path+"/levantamento-sigilo", url.Values{"lifted_on": {"2026-11-30"}, "decision": {"Decisão"}}).AssertFound()
	client.Post(path+"/liberacao", url.Values{"confirm": {"1"}}).AssertFound()

	if strictOf(t, firm, row.ID) {
		t.Error("an unsealed case is not strict")
	}
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "legal_case.strict_seal_disabled", "subject_id": row.ID, "user_id": admin.User.ID})
}

func TestAdministratorsSeeEveryStrictCaseAndTheirViewsAreLogged(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	owner, administrator := firm.Lawyer(), firm.Admin()
	row := secretCase(firm, owner)

	administrator.Client().Get(dossierPath(row.ID)).AssertOK()
	firm.Client.AssertDatabaseHas("sealed_case_views", db.Values{"legal_case_id": row.ID, "user_id": administrator.User.ID, "surface": "dossier"})
	partnerOf(firm).Client().Get(dossierPath(row.ID)).AssertNotFound()
}
