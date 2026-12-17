package feature_test

import (
	"context"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/tests"
)

const titlesPath = "/erp/financeiro/titulos"

// finSettlementID returns the settlement row that booked the ledger entry.
func finSettlementID(ctx context.Context, firmID, entryID int64) int64 {
	return finInt(ctx, "SELECT id FROM finance_title_settlements WHERE firm_id = ? AND entry_id = ?", firmID, entryID)
}

func finTitleStatus(ctx context.Context, firmID, titleID int64) string {
	return finString(ctx, "SELECT status FROM finance_titles WHERE firm_id = ? AND id = ?", firmID, titleID)
}

func finUndo(t testing.TB, firm *tests.Firm, m *tests.Member, settlement int64, on string) int64 {
	t.Helper()
	id, err := finance.UndoTitleSettlement(firm.Client.Context(), firm.Model.ID, settlement, m.Membership.ID, m.User.ID, on)
	if err != nil {
		t.Fatalf("undo: %v", err)
	}

	return id
}

func finPaid(ctx context.Context, firmID, titleID int64) int64 {
	return finInt(ctx, `SELECT COALESCE(sum(principal_cents), 0)::bigint FROM finance_title_settlements
		WHERE firm_id = ? AND title_id = ? AND reversed_by_entry_id IS NULL`, firmID, titleID)
}

func finRowsOf(ctx context.Context, query string, args ...any) []string {
	rows, err := db.Select[string](ctx, query, args...)
	if err != nil {
		panic(err)
	}

	return rows
}
