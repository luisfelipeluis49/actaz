// Package finance serves the Financeiro pages and actions: accounts, categories, ledger, titles, books.
package finance

import (
	"context"
	"strconv"
	"strings"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

const indexPath = "/erp/financeiro"

// existsSQL holds the fixed lookups ensureExists may run (no table name is ever interpolated).
var existsSQL = map[string]string{
	"finance_accounts":       "SELECT id FROM finance_accounts WHERE firm_id = ? AND id = ?",
	"finance_categories":     "SELECT id FROM finance_categories WHERE firm_id = ? AND id = ?",
	"finance_entries":        "SELECT id FROM finance_entries WHERE firm_id = ? AND id = ?",
	"finance_titles":         "SELECT id FROM finance_titles WHERE firm_id = ? AND id = ?",
	"finance_title_settle":   "SELECT id FROM finance_title_settlements WHERE firm_id = ? AND id = ?",
	"contacts":               "SELECT id FROM contacts WHERE firm_id = ? AND id = ?",
	"legal_cases":            "SELECT id FROM legal_cases WHERE firm_id = ? AND id = ?",
	"economic_indices":       "SELECT id FROM economic_indices WHERE firm_id = ? AND id = ?",
	"bank_statement_imports": "SELECT id FROM bank_statement_imports WHERE firm_id = ? AND id = ?",
	"bank_statement_lines":   "SELECT id FROM bank_statement_lines WHERE firm_id = ? AND id = ?",
}

// ensureExists answers the uniform 404 when the row is not in the firm.
func ensureExists(ctx context.Context, firmID int64, table string, id int64) error {
	rows, err := db.Select[int64](ctx, existsSQL[table], firmID, id)
	if err != nil {
		return err
	}
	if len(rows) == 0 {
		return httperr.NotFound()
	}

	return nil
}

// optionalTarget reads an id that the client sent as a JSON number, a JSON string or a form value. A malformed
// value is ignored here and fails validation later, as the Rust two-pass input does.
func optionalTarget(value any) (int64, bool) {
	switch v := value.(type) {
	case float64:
		return int64(v), v == float64(int64(v))
	case int64:
		return v, true
	case string:
		id, err := strconv.ParseInt(strings.TrimSpace(v), 10, 64)

		return id, err == nil
	default:
		return 0, false
	}
}

// requireID parses a required id field.
func requireID(field string, value *int64) (int64, error) {
	if value == nil {
		return 0, httperr.Field(field, "Selecione uma opção válida.")
	}

	return *value, nil
}

// optionalID returns the optional id as given.
func optionalID(_ string, value *int64) (*int64, error) { return value, nil }

func validDate(value string) bool {
	if len(value) != len("2006-01-02") {
		return false
	}
	_, err := date.Parse(value)

	return err == nil
}

func validMonth(value string) bool {
	if len(value) != len("2006-01") {
		return false
	}

	return validDate(value + "-01")
}

func validCompetence(value string) bool {
	return strings.HasSuffix(value, "-01") && validDate(value)
}

// pathID reads {id} from the route and proves the row belongs to the firm (uniform 404).
func pathID(r *web.Request, firmID int64, table string) (int64, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return 0, httperr.NotFound()
	}

	return id, ensureExists(r, firmID, table, id)
}
