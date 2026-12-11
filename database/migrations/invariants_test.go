package migrations_test

import (
	"context"
	"strings"
	"testing"

	"go.laravel.com/db"
)

// seedFirm inserts a firm and a user so tenant rows can reference them.
func seedFirm(t *testing.T, ctx context.Context, conn *db.DB) (firm, user int) {
	t.Helper()
	firm = insertID(t, ctx, conn, "insert into firms (name, slug) values ('Firm', 'firm') returning id")
	user = insertID(t, ctx, conn,
		"insert into users (name, email, password) values ('U', 'u@example.test', 'x') returning id")

	return firm, user
}

func insertID(t *testing.T, ctx context.Context, conn *db.DB, query string) int {
	t.Helper()
	ids, err := conn.Select[int](ctx, query)
	if err != nil || len(ids) != 1 {
		t.Fatalf("%s: %v %v", query, ids, err)
	}

	return ids[0]
}

// mustReject runs a statement the schema has to refuse and checks the message.
func mustReject(t *testing.T, ctx context.Context, conn *db.DB, want, query string) {
	t.Helper()
	_, err := conn.Exec(ctx, query)
	if err == nil || !strings.Contains(err.Error(), want) {
		t.Fatalf("%s: want an error containing %q, got %v", query, want, err)
	}
}

func TestInvariantTriggersFire(t *testing.T) {
	ctx, conn, migrator := scratch(t)
	if _, err := migrator.Migrate(ctx); err != nil {
		t.Fatal(err)
	}
	firm, user := seedFirm(t, ctx, conn)

	t.Run("a new firm gets its funnel, categories and rate bands", func(t *testing.T) { firmIsSeeded(t, ctx, conn) })
	t.Run("terminal funnel stages are protected", func(t *testing.T) {
		mustReject(t, ctx, conn, "Terminal funnel stages", "delete from funnel_stages where kind = 'won'")
	})
	t.Run("access reviews are append-only", func(t *testing.T) { accessReviewsAppendOnly(t, ctx, conn, firm, user) })
}

func firmIsSeeded(t *testing.T, ctx context.Context, conn *db.DB) {
	for _, table := range []string{"funnel_stages", "finance_categories", "rate_bands", "firm_tax_profiles"} {
		if count(t, ctx, conn, "select count(*) from "+table) == 0 {
			t.Errorf("%s was not seeded by the firms trigger", table)
		}
	}
}

func accessReviewsAppendOnly(t *testing.T, ctx context.Context, conn *db.DB, firm, user int) {
	exec(t, ctx, conn, "insert into access_reviews "+
		"(firm_id, reviewed_by_user_id, member_count, dormant_count, over_privileged_count) "+
		"values (?, ?, 1, 0, 0)", firm, user)
	mustReject(t, ctx, conn, "append-only", "update access_reviews set notes = 'x'")
	mustReject(t, ctx, conn, "append-only", "delete from access_reviews")
}
