// Package probe answers yes/no questions about rows with one query.
package probe

import (
	"context"

	"go.laravel.com/db"
)

// existsRow is the single row an Exists query returns when the probe matches.
type existsRow struct {
	One int `db:"one"`
}

// Exists reports whether inner, a SELECT with ? placeholders, returns a row.
func Exists(ctx context.Context, inner string, args ...any) (bool, error) {
	rows, err := db.Select[existsRow](ctx, "SELECT 1 AS one WHERE EXISTS ("+inner+")", args...)

	return len(rows) > 0, err
}
