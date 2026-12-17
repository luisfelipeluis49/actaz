package tests

import (
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/finance"
)

// FinanceAccount creates an active bank account of the firm with the opening balance in cents.
func (f *Firm) FinanceAccount(m *Member, name string, opening int64) int64 {
	f.T.Helper()

	id, err := finance.CreateAccount(f.Client.Context(), f.Model.ID, finance.NewAccount{
		Kind: "banco", Name: name, OpeningBalanceCents: opening, OpenedOn: "2027-04-01", AuditUserID: m.User.ID,
	})
	if err != nil {
		f.T.Fatalf("finance account: %v", err)
	}

	return id
}

// FinanceCategory returns the id of the firm's category with the code.
func (f *Firm) FinanceCategory(code string) int64 {
	f.T.Helper()

	id, err := db.SelectOne[int64](f.Client.Context(), "SELECT id FROM finance_categories WHERE firm_id = ? AND code = ?", f.Model.ID, code)
	if err != nil {
		f.T.Fatalf("finance category %q: %v", code, err)
	}

	return id
}

// FinanceEntry books a manual ledger entry through the service; change adjusts it first.
func (f *Firm) FinanceEntry(m *Member, account int64, code, direction string, cents int64, change ...func(*finance.NewEntry)) int64 {
	f.T.Helper()

	input := finance.NewEntry{
		AccountID: account, CategoryID: f.FinanceCategory(code), AmountCents: cents, Direction: direction,
		OccurredOn: "2027-04-01", CompetenceMonth: "2027-04-01", Description: "Teste",
		CreatedBy: m.Membership.ID, AuditUserID: m.User.ID,
	}
	for _, apply := range change {
		apply(&input)
	}
	id, err := finance.CreateEntry(f.Client.Context(), f.Model.ID, input)
	if err != nil {
		f.T.Fatalf("finance entry: %v", err)
	}

	return id
}
