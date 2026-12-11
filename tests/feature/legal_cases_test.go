package feature_test

import (
	"encoding/json"
	"fmt"
	"net/url"
	"reflect"
	"strconv"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

const (
	casesPath   = "/erp/juridico/processos"
	casePath    = "/erp/juridico/cases/"
	validNumber = "1000123-35.2024.8.26.0100"
)

func judicialForm(title string) url.Values {
	return url.Values{
		"case_type": {"judicial"}, "title": {title}, "status": {"active"}, "case_number": {"10001233520248260100"},
		"court": {"TJSP"}, "court_unit": {"2ª Vara Cível"}, "district": {"Foro Central Cível"}, "state": {"SP"},
		"instance": {"first"}, "phase": {"knowledge"}, "practice_area": {"direito-empresarial"},
		"opposing_party": {"Empresa Ré Ltda."}, "cause_value": {"1.234,56"}, "opened_on": {"2024-03-15"},
		"description": {"Ação de cobrança."},
	}
}

func with(form url.Values, key, value string) url.Values {
	form.Set(key, value)

	return form
}

func caseTitled(t testing.TB, firm *tests.Firm, title string) models.LegalCase {
	t.Helper()

	row, err := model.Query[models.LegalCase]().WhereEq("title", title).WhereEq("firm_id", firm.Model.ID).First(firm.Client.Context())
	if err != nil {
		t.Fatalf("case %q: %v", title, err)
	}

	return row
}

func TestGuestsAreRedirectedToLogin(t *testing.T) {
	t.Parallel()

	tests.NewFirm(t).Client.WithoutRedirects().Get(casesPath).AssertRedirect("/login")
}

func TestIndexListsOnlyTheCurrentFirmsCases(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	home.Case(func(c *models.LegalCase) { c.Title = "Processo do Escritório A" })
	other.Case(func(c *models.LegalCase) { c.Title = "Processo Sigiloso B" })

	home.Admin().Client().Get(casesPath).AssertOK().AssertInertia("Erp/Law/Cases/Index").
		AssertProp("cases.data.0.title", "Processo do Escritório A").AssertProp("cases.total", float64(1)).
		AssertPropMissing("cases.data.1")
	other.Admin().Client().Get(casesPath).AssertOK().AssertProp("cases.data.0.title", "Processo Sigiloso B").AssertPropMissing("cases.data.1")
}

func otherFirmCase(other *tests.Firm) {
	foreign := other.Contact(func(c *models.Contact) { c.Name = "Maria Outra Firma" })
	other.Case(func(c *models.LegalCase) {
		c.Title, c.ContactID, c.CaseNumber = "Cobrança da firma B", &foreign.ID, ptr("1234567-33.2019.8.26.0053")
	})
}

func TestIndexSearchesByCnjNumberTitleAndClientName(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	client := home.Contact(func(c *models.Contact) { c.Name = "Maria Cliente" })
	home.Case(func(c *models.LegalCase) { c.Title, c.CaseNumber = "Cobrança contratual", ptr(validNumber) })
	home.Case(func(c *models.LegalCase) { c.Title, c.ContactID = "Reclamação trabalhista", &client.ID })
	otherFirmCase(other)
	admin := home.Admin().Client()

	wantSearchFinds(t, admin, map[string]string{
		"1000123-35": "Cobrança contratual", "10001233520248260100": "Cobrança contratual",
		"trabalhista": "Reclamação trabalhista", "maria": "Reclamação trabalhista",
	})
	admin.Get(casesPath + "?q=1234567").AssertOK().AssertPropMissing("cases.data.0")
}

func wantSearchFinds(t testing.TB, client *laraveltest.Client, wants map[string]string) {
	t.Helper()

	for query, want := range wants {
		client.Get(casesPath+"?q="+url.QueryEscape(query)).AssertOK().AssertProp("cases.data.0.title", want).AssertPropMissing("cases.data.1")
	}
}

func TestIndexFiltersByStatusTypeAreaAndResponsible(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()
	firm.Case(func(c *models.LegalCase) {
		c.Title, c.PracticeArea, c.ResponsibleUserID = "Ativo judicial", ptr("direito-tributario"), &admin.User.ID
	})
	firm.Case(func(c *models.LegalCase) { c.Title, c.Status = "Arquivado", "archived" })
	firm.Case(func(c *models.LegalCase) { c.Title, c.CaseType = "Consultoria", models.CaseTypeExtrajudicial })

	for query, want := range map[string]string{
		"status=archived": "Arquivado", "case_type=extrajudicial": "Consultoria",
		"practice_area=direito-tributario": "Ativo judicial", "responsible_user_id=" + strconv.FormatInt(admin.User.ID, 10): "Ativo judicial",
	} {
		admin.Client().Get(casesPath+"?"+query).AssertOK().AssertProp("cases.data.0.title", want).AssertPropMissing("cases.data.1")
	}
	admin.Client().Get(casesPath+"?status=bogus").AssertOK().AssertProp("cases.total", float64(3))
}

func TestViewingCasesRequiresTheViewPermission(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := firm.Case()
	outsider := firm.UserWith().Client()

	tests.AssertForbidden(t, outsider.Get(casesPath))
	tests.AssertForbidden(t, outsider.Get(fmt.Sprintf("%s%d/editar", casePath, row.ID)))
	firm.Staff().Client().Get(casesPath).AssertOK().AssertProp("can_manage", false)
}

func TestOtherFirmsCasesAreNotFound(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	foreign := other.Case(func(c *models.LegalCase) { c.Title = "Processo Sigiloso B" })
	admin := home.Admin().Client()
	one := fmt.Sprintf("%s%d", casePath, foreign.ID)

	admin.Get(one + "/editar").AssertNotFound()
	admin.Put(one, judicialForm("Tentativa")).AssertNotFound()
	admin.Put(one+"/confidencialidade", url.Values{"confidentiality_level": {"confidencial"}}).AssertNotFound()
	home.Client.AssertDatabaseHas("legal_cases", db.Values{"id": foreign.ID, "title": "Processo Sigiloso B"})
}

func TestCreatingAJudicialCaseNormalizesTheCNJNumberAndLogsActivity(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, client := firm.Admin(), firm.Contact()
	admin.Client().Get(casesPath + "/novo").AssertOK().AssertInertia("Erp/Law/Cases/Form")

	form := with(with(judicialForm("Cobrança contra Ré"), "contact_id", strconv.FormatInt(client.ID, 10)),
		"responsible_user_id", strconv.FormatInt(admin.User.ID, 10))
	admin.Client().WithoutRedirects().Post(casesPath, form).AssertFound()

	row := caseTitled(t, firm, "Cobrança contra Ré")
	if *row.CaseNumber != validNumber || *row.CauseValueCents != 123_456 || row.CaseType != "judicial" || *row.State != "SP" || row.IsSealed {
		t.Errorf("stored case %+v", row)
	}
	wantOwners(t, row, client.ID, admin.User.ID)
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"firm_id": firm.Model.ID, "user_id": admin.User.ID,
		"action": "legal_case.created", "subject_type": "LegalCase", "subject_id": row.ID})
}

func wantOwners(t testing.TB, row models.LegalCase, client, lawyer int64) {
	t.Helper()

	if *row.ContactID != client || *row.ResponsibleUserID != lawyer {
		t.Error("client and responsible lawyer must be stored")
	}
}

func TestInvalidCNJCheckDigitsAreRejectedInPtBR(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin().Client().WithoutRedirects()

	bad := admin.Post(casesPath, with(judicialForm("Dígito errado"), "case_number", "1000123-36.2024.8.26.0100"))
	bad.AssertInvalidMessage("case_number", "dígito verificador")
	admin.Post(casesPath, with(judicialForm("Formato errado"), "case_number", "123-45")).
		AssertInvalidMessage("case_number", "NNNNNNN-DD.AAAA.J.TR.OOOO")
	firm.Client.AssertDatabaseCount("legal_cases", 0)
}

func TestAJudicialCaseMayBeRegisteredBeforeFiling(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	firm.Admin().Client().WithoutRedirects().Post(casesPath, with(judicialForm("Pré-ajuizamento"), "case_number", "")).AssertFound()

	firm.Client.AssertDatabaseHas("legal_cases", db.Values{"title": "Pré-ajuizamento", "case_number": nil})
}

func TestStoreValidatesRequiredFieldsAndChoices(t *testing.T) {
	t.Parallel()

	form := url.Values{"case_type": {"other"}, "title": {""}, "status": {"deleted"}, "state": {"XX"}, "practice_area": {"astrologia"},
		"cause_value": {"1234.56"}, "opened_on": {"2024-03-15"}, "closed_on": {"2024-03-01"}}
	res := tests.NewFirm(t).Admin().Client().WithoutRedirects().Post(casesPath, form)

	for field, text := range map[string]string{"case_type": "Escolha", "title": "Informe o título", "status": "Escolha",
		"state": "Escolha", "practice_area": "Escolha", "cause_value": "valor", "closed_on": "encerramento"} {
		res.AssertInvalidMessage(field, text)
	}
}

func TestExtrajudicialCasesRequireASubjectAndDropCourtFields(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin().Client().WithoutRedirects()
	admin.Post(casesPath, url.Values{"case_type": {"extrajudicial"}, "title": {"Negociação"}, "status": {"active"}}).
		AssertInvalidMessage("subject", "Informe o assunto")

	form := with(with(judicialForm("Negociação de contrato"), "case_type", "extrajudicial"), "subject", "Negociação contratual")
	admin.Post(casesPath, form).AssertFound()

	row := caseTitled(t, firm, "Negociação de contrato")
	if row.CaseType != "extrajudicial" || *row.Subject != "Negociação contratual" || *row.OpposingParty != "Empresa Ré Ltda." {
		t.Errorf("stored case %+v", row)
	}
	if row.CaseNumber != nil || row.Court != nil || row.CourtUnit != nil || row.Instance != nil {
		t.Error("judicial-only fields must be dropped")
	}
}

func TestACollaboratorWithoutManagePermissionCannotCreateOrUpdate(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := firm.Case(func(c *models.LegalCase) { c.Title = "Original" })
	staff := firm.Staff().Client()
	one := fmt.Sprintf("%s%d", casePath, row.ID)

	tests.AssertForbidden(t, staff.Get(casesPath+"/novo"))
	tests.AssertForbidden(t, staff.Post(casesPath, judicialForm("Não autorizado")))
	tests.AssertForbidden(t, staff.Get(one+"/editar"))
	tests.AssertForbidden(t, staff.Put(one, judicialForm("Alterado")))
	firm.Client.AssertDatabaseMissing("legal_cases", db.Values{"title": "Não autorizado"})
	firm.Client.AssertDatabaseHas("legal_cases", db.Values{"id": row.ID, "title": "Original"})
}

func deactivate(t testing.TB, member *tests.Member) {
	t.Helper()

	if _, err := db.Exec(member.Firm.Client.Context(), "UPDATE firm_user SET active = false WHERE id = ?", member.Membership.ID); err != nil {
		t.Fatal(err)
	}
}

func TestClientAndResponsibleMustBelongToTheFirm(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	foreign, stranger := other.Contact(), other.Admin()
	inactive := home.Lawyer()
	deactivate(t, inactive)
	admin := home.Admin().Client().WithoutRedirects()

	form := with(with(judicialForm("Cliente alheio"), "contact_id", strconv.FormatInt(foreign.ID, 10)),
		"responsible_user_id", strconv.FormatInt(stranger.User.ID, 10))
	res := admin.Post(casesPath, form)
	res.AssertInvalidMessage("contact_id", "cliente").AssertInvalidMessage("responsible_user_id", "responsável")
	admin.Post(casesPath, with(judicialForm("Membro inativo"), "responsible_user_id", strconv.FormatInt(inactive.User.ID, 10))).
		AssertInvalid("responsible_user_id")
	home.Client.AssertDatabaseCount("legal_cases", 0)
}

func TestUpdatingACaseLogsChangesAndStatusTransitions(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := firm.Case(func(c *models.LegalCase) { c.Title = "Antes" })
	admin := firm.Admin().Client().WithoutRedirects()
	one := fmt.Sprintf("%s%d", casePath, row.ID)

	admin.Get(one+"/editar").AssertOK().AssertInertia("Erp/Law/Cases/Form").AssertProp("legal_case.id", float64(row.ID))
	admin.Put(one, with(judicialForm("Depois"), "status", "archived")).AssertFound()

	updated := caseTitled(t, firm, "Depois")
	if updated.Status != "archived" || *updated.CaseNumber != validNumber || updated.ClosedOn != nil {
		t.Errorf("updated case %+v", updated)
	}
	wantChangeLogs(t, firm, row.ID)
}

func wantChangeLogs(t testing.TB, firm *tests.Firm, id int64) {
	t.Helper()

	status, err := db.Select[logRow](firm.Client.Context(),
		"SELECT metadata::text AS metadata FROM activity_log WHERE action = 'legal_case.status_changed' AND subject_id = ?", id)
	if err != nil || len(status) != 1 || !sameJSON(status[0].Metadata, `{"from":"active","to":"archived"}`) {
		t.Fatalf("status log %v: %v", status, err)
	}
	updated, err := db.Select[logRow](firm.Client.Context(),
		"SELECT metadata::text AS metadata FROM activity_log WHERE action = 'legal_case.updated' AND subject_id = ?", id)
	if err != nil || len(updated) != 1 || strings.Contains(updated[0].Metadata, "Depois") {
		t.Fatalf("the update log lists field names, never values: %v %v", updated, err)
	}
}

// sameJSON compares two JSON objects whatever the key order: a jsonb column
// reorders keys (shorter first), a json column keeps the written order.
func sameJSON(got, want string) bool {
	var a, b map[string]any

	return json.Unmarshal([]byte(got), &a) == nil && json.Unmarshal([]byte(want), &b) == nil && reflect.DeepEqual(a, b)
}

func wantMarkedInactive(t testing.TB, page *webtest.Response) {
	t.Helper()

	if !strings.Contains(string(page.Body), "(inativo)") {
		t.Error("a deactivated responsible must stay in the select, marked as inactive")
	}
}

func TestEditingKeepsADeactivatedResponsibleButRejectsAssigningOne(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	former := firm.Lawyer()
	row := firm.Case(func(c *models.LegalCase) { c.Title, c.ResponsibleUserID = "Caso antigo", &former.User.ID })
	other := firm.Case()
	deactivate(t, former)
	admin := firm.Admin().Client().WithoutRedirects()
	form := with(judicialForm("Caso antigo renomeado"), "responsible_user_id", strconv.FormatInt(former.User.ID, 10))

	wantMarkedInactive(t, admin.Get(fmt.Sprintf("%s%d/editar", casePath, row.ID)).AssertOK())
	admin.Put(fmt.Sprintf("%s%d", casePath, row.ID), form).AssertFound()
	if kept := caseTitled(t, firm, "Caso antigo renomeado"); *kept.ResponsibleUserID != former.User.ID {
		t.Error("the stored responsible must be kept")
	}
	admin.Put(fmt.Sprintf("%s%d", casePath, other.ID), form).AssertInvalid("responsible_user_id")
}

func TestConfidentialityRaisesWithoutReasonAndReducesOnlyWithOne(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := firm.Case()
	admin := firm.Admin()
	path := fmt.Sprintf("%s%d/confidencialidade", casePath, row.ID)
	client := admin.Client().WithoutRedirects()

	client.Put(path, url.Values{"confidentiality_level": {"confidencial"}}).AssertFound()
	firm.Client.AssertDatabaseHas("legal_cases", db.Values{"id": row.ID, "confidentiality_level": "confidencial"})
	firm.Client.AssertDatabaseHas("case_members", db.Values{"legal_case_id": row.ID, "user_id": admin.User.ID})

	client.Put(path, url.Values{"confidentiality_level": {"normal"}}).AssertInvalid("reason")
	client.Put(path, url.Values{"confidentiality_level": {"normal"}, "reason": {"  Caso público  "}}).AssertFound()
	firm.Client.AssertDatabaseHas("legal_cases", db.Values{"id": row.ID, "confidentiality_level": "normal"})
}

func TestASealedCaseKeepsItsLevelAndCannotBeUnsealedByTheForm(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()
	sealed := firm.SealedCase(admin)
	one := fmt.Sprintf("%s%d", casePath, sealed.ID)
	client := admin.Client().WithoutRedirects()

	client.Put(one+"/confidencialidade", url.Values{"confidentiality_level": {"normal"}, "reason": {"x"}}).
		AssertInvalid("confidentiality_level")
	client.Put(one, with(judicialForm("Aberto"), "is_sealed", "")).AssertInvalid("is_sealed")
	firm.Client.AssertDatabaseHas("legal_cases", db.Values{"id": sealed.ID, "is_sealed": true})
}
