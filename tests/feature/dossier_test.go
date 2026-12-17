package feature_test

import (
	"fmt"
	"net/url"
	"strconv"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/tests"
)

func dossierPath(id int64) string { return fmt.Sprintf("%s%d", casePath, id) }

func TestTheDossierRequiresTheViewPermission(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := firm.Case()

	tests.AssertForbidden(t, firm.UserWith().Client().Get(dossierPath(row.ID)))
	firm.Staff().Client().Get(dossierPath(row.ID)).AssertOK().AssertInertia("Erp/Law/Cases/Show").AssertProp("can_manage", false)
}

func TestDossierShowsClientDeadlinesTasksAndTimelineOfTheCase(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()
	row := seedDossierData(t, firm, admin)

	admin.Client().Get(dossierPath(row.ID)).AssertOK().AssertInertia("Erp/Law/Cases/Show").
		AssertProp("legal_case.id", float64(row.ID)).AssertProp("legal_case.cause_value_cents", float64(150_000)).
		AssertProp("legal_case.cause_value", "1.500,00").AssertProp("client.name", "Cliente Dossiê").
		AssertProp("responsible.name", admin.User.Name).
		AssertProp("deadlines.0.title", "Contestação").AssertPropMissing("deadlines.1").
		AssertProp("tasks.0.title", "Juntar procuração").AssertProp("activity.0.action", "legal_case.created").
		AssertProp("can_manage", true).AssertProp("legal_case.is_sealed", false).AssertPropMissing("tasks.1")
}

func seedDossierData(t testing.TB, firm *tests.Firm, admin *tests.Member) models.LegalCase {
	t.Helper()

	client := firm.Contact(func(c *models.Contact) { c.Name = "Cliente Dossiê" })
	row := firm.Case(func(c *models.LegalCase) {
		c.ContactID, c.ResponsibleUserID, c.CauseValueCents = &client.ID, &admin.User.ID, ptr(int64(150_000))
	})
	other := firm.Case()
	firm.Deadline(row.ID, func(d *models.Deadline) { d.Title = "Contestação" })
	firm.Deadline(other.ID, func(d *models.Deadline) { d.Title = "Prazo de outro processo" })
	firm.Task(func(t *models.Task) { t.LegalCaseID, t.Title = &row.ID, "Juntar procuração" })
	firm.Client.AssertDatabaseCount("tasks", 1)
	logCreated(t, firm, admin, row)

	return row
}

func logCreated(t testing.TB, firm *tests.Firm, admin *tests.Member, row models.LegalCase) {
	t.Helper()

	_, err := models.RecordActivity(firm.Client.Context(), models.Activity{
		FirmID: &firm.Model.ID, UserID: &admin.User.ID, Action: "legal_case.created", SubjectType: "LegalCase", SubjectID: &row.ID, Metadata: struct{}{},
	})
	if err != nil {
		t.Fatal(err)
	}
}

func TestOtherFirmsCannotOpenTheDossier(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	row := other.Case()

	home.Admin().Client().Get(dossierPath(row.ID)).AssertNotFound()
	home.Admin().Client().Get(casePath + "not-a-number").AssertNotFound()
}

func TestMembersSeeTheRealTextInTheSealedDossier(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()
	row := secretCase(firm, admin)

	admin.Client().Get(dossierPath(row.ID)).AssertOK().AssertProp("legal_case.title", sealedTitle).
		AssertProp("legal_case.description", sealedNotes).AssertProp("legal_case.is_sealed", true).
		AssertProp("confidentiality.is_sealed", true).AssertProp("confidentiality.members.0.user_id", float64(admin.User.ID)).
		AssertPropMissing("confidentiality.members.1")
}

func TestNonMembersGetNothingFromASealedDossier(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := secretCase(firm, firm.Admin())
	res := firm.Lawyer().Client().Get(dossierPath(row.ID))

	wantNoSealedText(t, string(res.Body))
	res.AssertNotFound()
}

func TestOpeningASealedDossierLogsOneViewWithIDsOnly(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, lawyer := firm.Admin(), firm.Admin()
	row := secretCase(firm, admin)

	lawyer.Client().Get(dossierPath(row.ID)).AssertOK()
	firm.Client.AssertDatabaseCount("sealed_case_views", 1)
	firm.Client.AssertDatabaseHas("sealed_case_views", db.Values{"legal_case_id": row.ID, "user_id": lawyer.User.ID, "surface": "dossier"})
	admin.Client().Get(dossierPath(row.ID)).AssertOK().AssertProp("confidentiality.views.0.surface", "dossier").
		AssertProp("confidentiality.views.1.user_name", lawyer.User.Name)
	wantAppendOnly(t, firm)
	wantNoViewForRefusals(t, firm)
}

func wantAppendOnly(t testing.TB, firm *tests.Firm) {
	t.Helper()

	if _, err := db.Exec(firm.Client.Context(), "UPDATE sealed_case_views SET surface = 'x'"); err == nil {
		t.Error("the view log must refuse updates")
	}
	if _, err := db.Exec(firm.Client.Context(), "DELETE FROM sealed_case_views"); err == nil {
		t.Error("the view log must refuse deletes")
	}
}

// wantNoViewForRefusals: a refused view is not logged and an unsealed case's
// dossier logs nothing.
func wantNoViewForRefusals(t testing.TB, firm *tests.Firm) {
	t.Helper()

	sealed := caseWith(t, firm, "is_sealed = true")
	firm.Lawyer().Client().Get(dossierPath(sealed.ID)).AssertNotFound()
	plain := firm.Case()
	firm.Admin().Client().Get(dossierPath(plain.ID)).AssertOK()
	firm.Client.AssertDatabaseCount("sealed_case_views", 2)
}

func TestOpeningAConfidentialDossierIsLogged(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()
	row := firm.Case(func(c *models.LegalCase) { c.ConfidentialityLevel = models.LevelConfidential })
	if err := legalcase.AddMember(firm.Client.Context(), firm.Model.ID, row.ID, admin.User.ID, nil); err != nil {
		t.Fatal(err)
	}

	admin.Client().Get(dossierPath(row.ID)).AssertOK()
	firm.Client.AssertDatabaseHas("confidential_access_logs", db.Values{"legal_case_id": row.ID, "user_id": admin.User.ID, "action": "open"})
	admin.Client().Get(dossierPath(row.ID)).AssertOK().AssertProp("confidentiality.confidential_views.0.action", "open")
}

func TestUnsealingRestoresPlainColumnsAndKeepsTheAllowList(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()
	row := secretCase(firm, admin)
	client := admin.Client().WithoutRedirects()
	path := dossierPath(row.ID)

	client.Post(path+"/liberacao", url.Values{"confirm": {"1"}}).AssertStatus(409)
	client.Post(path+"/levantamento-sigilo", url.Values{"lifted_on": {"2999-01-01"}, "decision": {"x"}}).AssertInvalid("lifted_on")
	client.Post(path+"/levantamento-sigilo", url.Values{"lifted_on": {"2026-11-30"}, "decision": {"Decisão que levantou o sigilo"}}).AssertFound()
	client.Post(path+"/liberacao", url.Values{}).AssertInvalid("confirm")
	client.Post(path+"/liberacao", url.Values{"confirm": {"1"}}).AssertFound()

	wantReleased(t, firm, row.ID, admin.User.ID)
}

func wantReleased(t testing.TB, firm *tests.Firm, id, member int64) {
	t.Helper()

	row := caseWith(t, firm, "id = "+strconv.FormatInt(id, 10))
	if row.IsSealed || row.SealedText != nil || row.Title != sealedTitle || *row.CaseNumber != sealedNumber {
		t.Errorf("the plain columns must come back: sealed=%v title=%q", row.IsSealed, row.Title)
	}
	firm.Client.AssertDatabaseHas("case_members", db.Values{"legal_case_id": id, "user_id": member})
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "legal_case.unsealed", "subject_id": id})
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "legal_case.released", "subject_id": id})
	firm.Lawyer().Client().Get(dossierPath(id)).AssertOK()
}

func TestWhoRecordedTheLiftingMayNotReleaseWhenAnotherPartnerExists(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, partner := firm.Admin(), firm.Admin()
	row := secretCase(firm, admin)
	client := admin.Client().WithoutRedirects()
	path := dossierPath(row.ID)

	client.Post(path+"/levantamento-sigilo", url.Values{"lifted_on": {"2026-11-30"}, "decision": {"Decisão"}}).AssertFound()
	client.Post(path+"/liberacao", url.Values{"confirm": {"1"}}).AssertInvalid("sod")
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "sod.refused", "subject_id": row.ID})
	if err := legalcase.AddMember(firm.Client.Context(), firm.Model.ID, row.ID, partner.User.ID, &admin.User.ID); err != nil {
		t.Fatal(err)
	}
	partner.Client().WithoutRedirects().Post(path+"/liberacao", url.Values{"confirm": {"1"}}).AssertFound()
	if caseWith(t, firm, "id = "+strconv.FormatInt(row.ID, 10)).IsSealed {
		t.Error("another partner may release the case")
	}
}
