package finance

import (
	"fmt"
	"net/http"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/support/exportguard"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// BookFilters is the month interval of the cash book.
type BookFilters struct {
	From  string `json:"from"`
	Until string `json:"until"`
}

func (f BookFilters) validate() error {
	if !validMonth(f.From) || !validMonth(f.Until) || f.From > f.Until {
		return httperr.Field("from", "Informe um intervalo mensal válido.")
	}

	return nil
}

// ShowBook handles GET /erp/financeiro/livro-caixa.
func ShowBook(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewFinance()); err != nil {
		return web.Fail(err)
	}
	filters, rows, err := loadBook(r)
	if err != nil {
		return web.Fail(err)
	}
	page, err := bookPage(r, filters, rows)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func bookPage(r *web.Request, filters BookFilters, rows []svc.BookRow) (pages.FinanceBook, error) {
	firm := *tenancy.CurrentFirm(r)
	recognition, err := db.SelectOne[string](r, "SELECT revenue_recognition FROM firms WHERE id = ?", firm.ID)

	return pages.FinanceBook{
		Firm: firm, Filters: pages.FinanceBookFilters{From: filters.From, Until: filters.Until}, Rows: rows,
		ReceiptsTotal: svc.CheckedTotal(rows, "entrada"), PaymentsTotal: svc.CheckedTotal(rows, "saida"), Recognition: recognition,
	}, err
}

func loadBook(r *web.Request) (BookFilters, []svc.BookRow, error) {
	filters, err := r.Query[BookFilters]()
	if err != nil {
		return filters, nil, err
	}
	if err := filters.validate(); err != nil {
		return filters, nil, err
	}
	rows, err := svc.Book(r, tenancy.FirmID(r), filters.From, filters.Until)

	return filters, rows, err
}

// ExportBook handles GET /erp/financeiro/livro-caixa.csv (Administrator only).
func ExportBook(r *web.Request) *web.Response {
	rows, err := exportBook(r)
	if err != nil {
		return web.Fail(err)
	}

	return csvResponse("livro-caixa.csv", bookCSV(rows))
}

func authorizeExport(r *web.Request, firmID, userID int64) error {
	if err := auth.Authorize(r, policies.ViewFinance()); err != nil {
		return err
	}
	if err := auth.Authorize(r, policies.ViewFinanceBook()); err != nil {
		return err
	}

	return exportguard.Authorize(r, firmID, userID)
}

func exportBook(r *web.Request) ([]svc.BookRow, error) {
	firmID, userID := tenancy.FirmID(r), models.CurrentUser(r).ID
	if err := authorizeExport(r, firmID, userID); err != nil {
		return nil, err
	}
	filters, rows, err := loadBook(r)
	if err != nil {
		return nil, err
	}
	if err := svc.AuditExport(r, firmID, "legacy_book", filters.From, filters.Until, userID); err != nil {
		return nil, err
	}

	return rows, exportguard.Record(r, firmID, userID, "finance_book_csv", len(rows))
}

func bookCSV(rows []svc.BookRow) string {
	cell := exportguard.Cell
	out := fmt.Sprintf("%s,%s,%s,%s\r\n", cell("categoria"), cell("codigo"), cell("direcao"), cell("total_centavos"))
	for _, row := range rows {
		out += fmt.Sprintf("%s,%s,%s,%s\r\n", cell(row.CategoryName), cell(row.CategoryCode), cell(row.Direction), row.TotalCents)
	}

	return out + fmt.Sprintf("%s,%s,,%s\r\n%s,%s,,%s\r\n", cell("TOTAL DE ENTRADAS"), cell(""), svc.CheckedTotal(rows, "entrada"),
		cell("TOTAL DE SAÍDAS"), cell(""), svc.CheckedTotal(rows, "saida"))
}

// csvResponse downloads body as a private CSV file.
func csvResponse(name, body string) *web.Response {
	return web.Text(body).WithStatus(http.StatusOK).
		WithHeader("Content-Type", "text/csv; charset=utf-8").
		WithHeader("Content-Disposition", fmt.Sprintf(`attachment; filename="%s"`, name)).
		WithHeader("Cache-Control", "private, no-store").
		WithHeader("X-Content-Type-Options", "nosniff")
}
