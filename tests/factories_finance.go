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

// TryFinanceTitle creates payable or receivable titles through the service and returns the error.
func (f *Firm) TryFinanceTitle(m *Member, kind, code string, cents int64, due string, installments int16, change ...func(*finance.NewTitle)) ([]int64, error) {
	f.T.Helper()

	input := finance.NewTitle{
		Kind: kind, CategoryID: f.FinanceCategory(code), Description: "Título de teste", IssuedOn: "2027-01-01", DueOn: due,
		CompetenceMonth: "2027-01-01", AmountCents: cents, Installments: installments,
		CreatedBy: m.Membership.ID, AuditUserID: m.User.ID,
	}
	for _, apply := range change {
		apply(&input)
	}

	return finance.CreateTitles(f.Client.Context(), f.Model.ID, input)
}

// FinanceTitle creates one title (the first installment id is returned) and fails the test on error.
func (f *Firm) FinanceTitle(m *Member, kind, code string, cents int64, due string, change ...func(*finance.NewTitle)) int64 {
	f.T.Helper()

	ids, err := f.TryFinanceTitle(m, kind, code, cents, due, 1, change...)
	if err != nil {
		f.T.Fatalf("finance title: %v", err)
	}

	return ids[0]
}

// FinanceSettle settles a title: principal, extra (acrescimo) and discount in cents.
func (f *Firm) FinanceSettle(m *Member, title, account int64, amounts [3]int64, paidOn string) (int64, error) {
	f.T.Helper()

	return finance.SettleTitle(f.Client.Context(), f.Model.ID, title, finance.NewSettlement{
		AccountID: account, PrincipalCents: amounts[0], AcrescimoCents: amounts[1], DescontoCents: amounts[2], PaidOn: paidOn,
		CreatedBy: m.Membership.ID, AuditUserID: m.User.ID,
	})
}
