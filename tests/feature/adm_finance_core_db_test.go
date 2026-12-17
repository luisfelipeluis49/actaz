package feature_test

import (
	"context"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/tests"
)

const insertLeg = `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on, competence_month,
	description, created_by, transfer_group_id) VALUES (?, ?, ?, ?, ?, '2027-04-01', '2027-04-01', 'plain', ?, ?::uuid)`

// finPair inserts two transfer legs straight into the table and checks the deferred group constraint.
func finPair(ctx context.Context, firm *tests.Firm, m *tests.Member, accounts [2]int64, amounts [2]int64, second, group string) error {
	category := firm.FinanceCategory("transferencia_contas")

	return db.Transaction(ctx, func(ctx context.Context) error {
		legs := [2]string{"saida", second}
		for i := range accounts {
			if _, err := db.Exec(ctx, insertLeg, firm.Model.ID, accounts[i], category, amounts[i], legs[i], m.Membership.ID, group); err != nil {
				return err
			}
		}
		_, err := db.Exec(ctx, "SET CONSTRAINTS finance_transfer_group_check IMMEDIATE")

		return err
	})
}

func TestDatabaseRejectsInvalidTransferGroups(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	from, to := firm.FinanceAccount(admin, "Origem SQL", 0), firm.FinanceAccount(admin, "Destino SQL", 0)
	category := firm.FinanceCategory("transferencia_contas")
	if !finFails(ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on, competence_month,
		description, created_by) VALUES (?, ?, ?, 100, 'saida', '2027-04-01', '2027-04-01', 'plain', ?)`, firm.Model.ID, from, category, admin.Membership.ID) {
		t.Fatal("an ungrouped transfer entry must be refused")
	}
	assertInvalidPairsRefused(t, firm, admin, from, to)
	assertMixedReversalGroupsRefused(t, firm, admin, from, to)
}

func assertInvalidPairsRefused(t *testing.T, firm *tests.Firm, admin *tests.Member, from, to int64) {
	t.Helper()
	ctx := firm.Client.Context()
	for _, bad := range []struct {
		accounts [2]int64
		amounts  [2]int64
		second   string
	}{{[2]int64{from, to}, [2]int64{100, 101}, "entrada"}, {[2]int64{from, to}, [2]int64{100, 100}, "saida"}, {[2]int64{from, from}, [2]int64{100, 100}, "entrada"}} {
		group := finString(ctx, "SELECT gen_random_uuid()::text")
		if finPair(ctx, firm, admin, bad.accounts, bad.amounts, bad.second, group) == nil {
			t.Fatalf("an invalid pair %+v must be refused", bad)
		}
	}
}

func assertMixedReversalGroupsRefused(t *testing.T, firm *tests.Firm, admin *tests.Member, from, to int64) {
	t.Helper()
	ctx := firm.Client.Context()
	group, err := finance.Transfer(ctx, firm.Model.ID, finance.NewTransfer{FromAccount: from, ToAccount: to, AmountCents: 100, OccurredOn: "2027-04-01",
		CompetenceMonth: "2027-04-01", Description: "Transferência íntegra", CreatedBy: admin.Membership.ID, AuditUserID: admin.User.ID})
	if err != nil {
		t.Fatal(err)
	}
	leg := finInt(ctx, "SELECT id FROM finance_entries WHERE firm_id = ? AND transfer_group_id::text = ? AND account_id = ?", firm.Model.ID, group, from)
	if mixedReversal(t, firm, admin, [3]int64{from, to, leg}) == nil {
		t.Fatal("a reversal group mixing an unrelated leg must be refused")
	}
}

func mixedReversal(t *testing.T, firm *tests.Firm, admin *tests.Member, ids [3]int64) error {
	t.Helper()
	ctx := firm.Client.Context()
	category := firm.FinanceCategory("transferencia_contas")
	reason, _ := crypt.EncryptString(ctx, "Estorno parcial")
	mixed := finString(ctx, "SELECT gen_random_uuid()::text")

	return db.Transaction(ctx, func(ctx context.Context) error {
		finExec(t, ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on, competence_month,
			description, created_by, reverses_entry_id, reversal_reason_encrypted, transfer_group_id)
			VALUES (?, ?, ?, 100, 'entrada', '2027-04-02', '2027-04-01', 'plain', ?, ?, ?, ?::uuid)`, firm.Model.ID, ids[0], category, admin.Membership.ID, ids[2], reason, mixed)
		finExec(t, ctx, insertLeg, firm.Model.ID, ids[1], category, 100, "saida", admin.Membership.ID, mixed)
		_, err := db.Exec(ctx, "SET CONSTRAINTS finance_transfer_group_check, finance_reversal_check IMMEDIATE")

		return err
	})
}

const reversalInsert = `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on, competence_month,
	description, created_by, reverses_entry_id, reversal_reason_encrypted) VALUES (?, ?, ?, ?, 'saida', '2027-04-02', '2027-04-01', 'plain', ?, ?, ?)`

func TestDatabaseRejectsMismatchedReversals(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	first, second := firm.FinanceAccount(admin, "Conta original", 0), firm.FinanceAccount(admin, "Conta diversa", 0)
	original, other := firm.FinanceCategory("honorarios_contratuais"), firm.FinanceCategory("software")
	id := firm.FinanceEntry(admin, first, "honorarios_contratuais", "entrada", 5_000)
	reason, _ := crypt.EncryptString(ctx, "Correção")
	for _, bad := range [][3]int64{{first, original, 4_999}, {first, other, 5_000}, {second, original, 5_000}} {
		if !finFails(ctx, reversalInsert, firm.Model.ID, bad[0], bad[1], bad[2], admin.Membership.ID, id, reason) {
			t.Fatalf("a mismatched reversal %v must be refused", bad)
		}
	}
	long := string(make([]byte, 161))
	if _, err := finance.ReverseEntry(ctx, firm.Model.ID, id, long, admin.Membership.ID, admin.User.ID, "2027-04-02"); err == nil {
		t.Fatal("a reason over 160 characters must be refused")
	}
}
