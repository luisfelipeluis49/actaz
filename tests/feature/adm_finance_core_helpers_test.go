package feature_test

import (
	"context"
	"maps"
	"net/http"
	"net/url"
	"strconv"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/webtest"
)

const financePath = "/erp/financeiro"

// finFails runs a statement that the database must refuse, inside a
// savepoint so the test transaction survives the error.
func finFails(ctx context.Context, query string, args ...any) bool {
	err := db.Transaction(ctx, func(ctx context.Context) error {
		_, err := db.Exec(ctx, query, args...)

		return err
	})

	return err != nil
}

func finString(ctx context.Context, query string, args ...any) string {
	value, err := db.SelectOne[string](ctx, query, args...)
	if err != nil {
		panic(err)
	}

	return value
}

func finInt(ctx context.Context, query string, args ...any) int64 {
	value, err := db.SelectOne[int64](ctx, query, args...)
	if err != nil {
		panic(err)
	}

	return value
}

func finEntryForm(account, category int64) url.Values {
	return url.Values{
		"account_id": {finStr(account)}, "category_id": {finStr(category)}, "amount_brl": {"1,00"}, "direction": {"saida"},
		"occurred_on": {"2027-04-01"}, "competence_month": {"2027-04-01"}, "description": {"Pessoal"},
	}
}

func finStr(value int64) string { return strconv.FormatInt(value, 10) }

func finExec(t testing.TB, ctx context.Context, query string, args ...any) {
	t.Helper()
	if _, err := db.Exec(ctx, query, args...); err != nil {
		t.Fatalf("%s: %v", query, err)
	}
}

func finRecognition(ctx context.Context, firmID int64) string {
	return finString(ctx, "SELECT revenue_recognition FROM firms WHERE id = ?", firmID)
}

func finSetRegime(t testing.TB, ctx context.Context, firmID int64, regime string) {
	t.Helper()
	finExec(t, ctx, "UPDATE firms SET tax_regime = ? WHERE id = ?", regime, firmID)
}

func finEntryCount(ctx context.Context, firmID int64) int64 {
	return finInt(ctx, "SELECT count(*) FROM finance_entries WHERE firm_id = ?", firmID)
}

func finRedirected(t testing.TB, res *webtest.Response) *webtest.Response {
	t.Helper()
	if res.Status != http.StatusFound && res.Status != http.StatusSeeOther {
		t.Fatalf("want a redirect, got %d: %s", res.Status, res.Body)
	}

	return res
}

func finBalance(ctx context.Context, firmID, accountID int64) int64 {
	return finInt(ctx, "SELECT balance_cents FROM finance_account_balances WHERE firm_id = ? AND account_id = ?", firmID, accountID)
}

func finEntryBody(account, category int64, extra map[string]any) map[string]any {
	body := map[string]any{
		"account_id": account, "category_id": category, "amount_brl": "1,00", "direction": "saida",
		"occurred_on": "2027-04-01", "competence_month": "2027-04-01", "description": "Pessoal",
	}
	maps.Copy(body, extra)

	return body
}

func finSetForm(t testing.TB, ctx context.Context, firmID int64, form, regime string) {
	t.Helper()
	finExec(t, ctx, "UPDATE firms SET legal_form = ?, tax_regime = ? WHERE id = ?", form, regime, firmID)
}
