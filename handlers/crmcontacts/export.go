package crmcontacts

import (
	"strconv"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/exportguard"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const exportLimit = 5000

// Export is the CSV of the filtered contacts, newest first, at most 5000 rows.
// It needs the export permission, counts against the per-minute limit and is
// audited with its row count.
func Export(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewContacts()); err != nil {
		return web.Fail(err)
	}

	filters, err := r.Query[Filters]()
	if err != nil {
		return web.Fail(err)
	}

	rows, err := exportRows(r, filters)
	if err != nil {
		return web.Fail(err)
	}

	return csvResponse(rows)
}

// exportRows checks the export guard, reads the rows and records the export.
func exportRows(r *web.Request, filters Filters) ([]models.Contact, error) {
	user, firmID := models.CurrentUser(r), tenancy.FirmID(r)
	if err := exportguard.Authorize(r, firmID, user.ID); err != nil {
		return nil, err
	}

	rows, err := filtered(r, filters).OrderByDesc("id").Limit(exportLimit).Get(r)
	if err != nil {
		return nil, err
	}

	return rows, exportguard.Record(r, firmID, user.ID, "contacts_csv", len(rows))
}

func csvResponse(rows []models.Contact) *web.Response {
	lines := []string{"id,nome,email,telefone,tipo,status,origem"}
	for _, c := range rows {
		lines = append(lines, strings.Join([]string{
			strconv.FormatInt(c.ID, 10), exportguard.Cell(c.Name), exportguard.Cell(deref(c.Email)), exportguard.Cell(deref(c.Phone)),
			exportguard.Cell(string(c.ContactType)), exportguard.Cell(string(c.Status)), exportguard.Cell(string(c.Source)),
		}, ","))
	}

	return web.Text(strings.Join(lines, "\r\n")+"\r\n").
		WithHeader("Content-Type", "text/csv; charset=utf-8").
		WithHeader("Content-Disposition", `attachment; filename="contatos.csv"`).
		WithHeader("Cache-Control", "private, no-store").
		WithHeader("X-Content-Type-Options", "nosniff")
}

func deref(text *string) string {
	if text == nil {
		return ""
	}

	return *text
}
