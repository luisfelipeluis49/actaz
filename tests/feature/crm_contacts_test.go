package feature_test

import (
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/exportguard"
	"go.laravel.com/db"
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/tests"
)

// Every contact route obeys the guest, no-permission and permission cases.
func TestTheContactRoutesObeyTheSecurityMatrix(t *testing.T) {
	tests.RunSecurityMatrix(t, []tests.Endpoint{
		{Name: "contact list", Method: tests.MethodGet, Path: "/erp/crm/contacts", Permission: policies.PermissionViewContacts},
		{Name: "client list", Method: tests.MethodGet, Path: "/erp/crm/clientes", Permission: policies.PermissionViewContacts},
		{Name: "triage form", Method: tests.MethodGet, Path: "/erp/crm/triagem", Permission: policies.PermissionManageContacts},
		{
			Name: "create a contact", Method: tests.MethodPost, Path: "/erp/crm/contacts", Permission: policies.PermissionManageContacts,
		},
	})
}

func TestTheContactListIsFirmScopedAndPaginated(t *testing.T) {
	t.Parallel()

	mine, theirs := tests.TwoFirms(t)
	mine.Contact(func(c *models.Contact) { c.Name = "Maria Visível" })
	theirs.Contact(func(c *models.Contact) { c.Name = "Outra Firma" })

	res := tests.Visit(mine.UserWith(policies.PermissionViewContacts).Client()).Get("/erp/crm/contacts?q=maria")
	tests.AssertInertia(t, res, "Erp/Crm/Contacts", map[string]any{"filters.q": "maria", "can_create": false, "contacts.total": float64(1)})
	tests.AssertNoLeak(t, res, "Outra Firma", "subject", "description", "tax_document_encrypted")
}

func TestCreatingAContactAsStaffOpensALeadAndRedirects(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	res := firm.Admin().Client().PostJSON("/erp/crm/contacts", map[string]any{"name": "Joana", "email": "joana@example.test"})
	if res.Status >= 400 {
		t.Fatalf("status %d: %s", res.Status, res.Body)
	}

	firm.Client.AssertDatabaseHas("contacts", db.Values{"firm_id": firm.Model.ID, "name": "Joana", "source": "manual"})
	tests.AssertValidation422(t, firm.Admin().Client().PostJSON("/erp/crm/contacts", map[string]any{"name": ""}), "name")
}

func TestTheContactCsvNeedsTheExportPermissionAndNeutralizesFormulas(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	firm.Contact(func(c *models.Contact) { c.Name = "=HYPERLINK(\"x\")" })

	viewer := firm.UserWith(policies.PermissionViewContacts)
	tests.AssertForbidden(t, viewer.Client().Get("/erp/crm/contacts.csv"))

	exporter := firm.UserWith(policies.PermissionViewContacts, exportguard.Permission)
	res := exporter.Client().Get("/erp/crm/contacts.csv")
	res.AssertOK()

	if !strings.HasPrefix(res.Body, "id,nome,email,telefone,tipo,status,origem\r\n") || !strings.Contains(res.Body, `"'=HYPERLINK(""x"")"`) {
		t.Fatalf("csv body: %q", res.Body)
	}

	firm.Client.AssertDatabaseHas("export_logs", db.Values{"firm_id": firm.Model.ID, "export_kind": "contacts_csv", "row_count": 1})
}
