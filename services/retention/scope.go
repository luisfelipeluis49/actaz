package retention

import (
	"context"
	"strings"

	"go.laravel.com/date"
	"go.laravel.com/db"
)

// FinalStatuses are the case statuses that mean the case was finally archived. With closed_on set they start the
// five-year clock; a case without closed_on is never purged.
var FinalStatuses = []string{"closed", "archived"}

const (
	finalStatusSQL = `c.status IN ('closed', 'archived') AND c.closed_on IS NOT NULL AND c.closed_on < ?`
	caseScopeSQL   = `(?::bigint IS NULL OR (c.id = ? AND c.firm_id = ?))`
)

type (
	argFinal  struct{} // expands {F}: finally archived and, when scoped, the one case
	argStatus struct{} // expands {S}: finally archived only
)

// scope is a purge over every firm or over one case.
type scope struct {
	cutoff date.Date
	firmID *int64
	caseID *int64
}

func (s scope) global() bool { return s.caseID == nil }

// expand replaces {F} and {S} in the statement and the matching sentinels in args, keeping the placeholders in order.
func (s scope) expand(query string, args []any) (string, []any) {
	query = strings.ReplaceAll(query, "{F}", finalStatusSQL+` AND `+caseScopeSQL)
	query = strings.ReplaceAll(query, "{S}", finalStatusSQL)

	out := make([]any, 0, len(args)+4)
	for _, arg := range args {
		switch arg.(type) {
		case argFinal:
			out = append(out, s.cutoff, s.caseID, s.caseID, s.firmID)
		case argStatus:
			out = append(out, s.cutoff)
		default:
			out = append(out, arg)
		}
	}

	return query, out
}

// exec runs one statement of the purge and returns the rows it changed.
func (s scope) exec(ctx context.Context, query string, args ...any) (int64, error) {
	query, args = s.expand(query, args)
	result, err := db.Exec(ctx, query, args...)
	if err != nil {
		return 0, err
	}

	return result.RowsAffected()
}

// run executes the statements in order, ignoring the counts.
func (s scope) run(ctx context.Context, statements []string, args func(string) []any) error {
	for _, query := range statements {
		if _, err := s.exec(ctx, query, args(query)...); err != nil {
			return err
		}
	}

	return nil
}
