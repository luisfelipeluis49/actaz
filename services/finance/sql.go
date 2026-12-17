package finance

import (
	"context"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// exists runs one `SELECT EXISTS (...)` style query and reports its boolean.
func exists(ctx context.Context, query string, args ...any) (bool, error) {
	return db.SelectOne[bool](ctx, "SELECT EXISTS ("+query+")", args...)
}

// settingOn reports whether a transaction-local actaz.* setting is 'on'.
func settingOn(ctx context.Context, key string) (bool, error) {
	return db.SelectOne[bool](ctx, "SELECT COALESCE(current_setting(?, true), '') = 'on'", key)
}

// requireRow answers 404 when a locking SELECT found no row.
func requireRow(ctx context.Context, query string, args ...any) error {
	ids, err := db.Select[int64](ctx, query, args...)
	if err != nil {
		return err
	}
	if len(ids) == 0 {
		return httperr.NotFound()
	}

	return nil
}
