package finance

import (
	"slices"
	"strconv"
	"strings"

	"go.laravel.com/web"

	svc "github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// TitleFilters echoes the query of the titles page.
type TitleFilters struct {
	Status     string `json:"status"`
	Overdue    string `json:"overdue"`
	DueFrom    string `json:"due_from"`
	DueUntil   string `json:"due_until"`
	CategoryID string `json:"category_id"`
	ContactID  string `json:"contact_id"`
}

type titleQuery struct {
	Kind string `json:"kind"`
	TitleFilters
}

// titleFilters reads and checks the query: a foreign category or contact answers 404 before any 422.
func titleFilters(r *web.Request, firmID int64) (string, titleQuery, error) {
	q, err := r.Query[titleQuery]()
	if err != nil {
		return "", q, err
	}
	if err := ensureFilterRefs(r, firmID, q); err != nil {
		return "", q, err
	}
	kind := q.Kind
	if kind == "" {
		kind = "pagar"
	}
	if kind != "pagar" && kind != "receber" {
		return "", q, httperr.Field("kind", "Selecione contas a pagar ou a receber.")
	}

	return kind, q, validateTitleFilters(q)
}

func ensureFilterRefs(r *web.Request, firmID int64, q titleQuery) error {
	for _, ref := range []struct{ table, field, value, message string }{
		{"finance_categories", "category_id", q.CategoryID, "Informe uma categoria válida."},
		{"contacts", "contact_id", q.ContactID, "Informe um contato válido."},
	} {
		if ref.value == "" {
			continue
		}
		id, err := strconv.ParseInt(strings.TrimSpace(ref.value), 10, 64)
		if err != nil {
			return httperr.Field(ref.field, ref.message)
		}
		if err := ensureExists(r, firmID, ref.table, id); err != nil {
			return err
		}
	}

	return nil
}

func validateTitleFilters(q titleQuery) error {
	if q.Overdue != "" && q.Overdue != "true" && q.Overdue != "false" {
		return httperr.Field("overdue", "Selecione um filtro de vencimento válido.")
	}
	statuses := []string{"aberto", "parcial", "quitado", "cancelado"}
	if (q.Status != "" && !slices.Contains(statuses, q.Status)) || (q.DueFrom != "" && !validDate(q.DueFrom)) ||
		(q.DueUntil != "" && !validDate(q.DueUntil)) || (q.DueFrom != "" && q.DueUntil != "" && q.DueFrom > q.DueUntil) {
		return httperr.Field("due_from", "Confira os filtros de vencimento.")
	}

	return nil
}

// applyTitleFilters keeps the titles that match every filter that was sent.
func applyTitleFilters(titles []svc.FinanceTitle, q titleQuery) []svc.FinanceTitle {
	category, _ := strconv.ParseInt(strings.TrimSpace(q.CategoryID), 10, 64)
	contact, _ := strconv.ParseInt(strings.TrimSpace(q.ContactID), 10, 64)
	out := make([]svc.FinanceTitle, 0, len(titles))
	for _, t := range titles {
		if matchesTitle(t, q, category, contact) {
			out = append(out, t)
		}
	}

	return out
}

func matchesTitle(t svc.FinanceTitle, q titleQuery, category, contact int64) bool {
	return (q.Status == "" || t.Status == q.Status) &&
		(q.Overdue == "" || t.Overdue == (q.Overdue == "true")) &&
		(q.DueFrom == "" || t.DueOn >= q.DueFrom) && (q.DueUntil == "" || t.DueOn <= q.DueUntil) &&
		(q.CategoryID == "" || t.CategoryID == category) &&
		(q.ContactID == "" || (t.ContactID != nil && *t.ContactID == contact))
}
