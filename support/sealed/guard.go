package sealed

import (
	"context"
	"fmt"

	"go.laravel.com/db"
)

// lift opens the column's immutability guard for the current transaction and returns the function that closes it.
// Both guards are transaction-bound: set_config(..., true) ends with the transaction, and ALTER TABLE takes an exclusive
// lock until commit, so no other session ever sees the table unguarded (the reason Rust does the same).
func lift(ctx context.Context, col Column) (func(context.Context) error, error) {
	switch {
	case col.Mode == ModeTrigger:
		return liftTrigger(ctx, col)
	case col.Guard != "":
		return liftSetting(ctx, col.Guard)
	default:
		return func(context.Context) error { return nil }, nil
	}
}

func liftSetting(ctx context.Context, name string) (func(context.Context) error, error) {
	previous, err := db.SelectOne[string](ctx, "select coalesce(current_setting(?, true), '')", name)
	if err != nil {
		return nil, err
	}
	if _, err := db.Exec(ctx, "select set_config(?, 'on', true)", name); err != nil {
		return nil, err
	}

	return func(ctx context.Context) error {
		_, err := db.Exec(ctx, "select set_config(?, ?, true)", name, previous)

		return err
	}, nil
}

func liftTrigger(ctx context.Context, col Column) (func(context.Context) error, error) {
	if _, err := db.Exec(ctx, fmt.Sprintf("alter table %s disable trigger %s", quoteIdent(col.Table), quoteIdent(col.Guard))); err != nil {
		return nil, err
	}

	return func(ctx context.Context) error {
		_, err := db.Exec(ctx, fmt.Sprintf("alter table %s enable trigger %s", quoteIdent(col.Table), quoteIdent(col.Guard)))

		return err
	}, nil
}
