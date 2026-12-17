package feature_test

import (
	"context"
	"net/url"
	"strings"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/tests"
)

const protectedNumber = "123456789012"

// TestAccountNumberIsMaskedAndRotated stays serial: it runs sealed:rotate-keys.
func TestAccountNumberIsMaskedAndRotated(t *testing.T) {
	client, old, current := rotationClient(t, "aes-256-cbc")
	firm := tests.FirmIn(t, client)
	admin := firm.Admin()
	ctx := client.Context()
	account, entry := seedOldKeyFinance(t, firm, admin, old)
	assertMaskedPage(t, firm, admin)
	reversal := reverseWithOldReason(t, firm, admin, old, entry)
	assertShortNumberMasked(t, firm, admin)
	assertFailedFormKeepsNumberOut(t, firm, admin)
	client.Command("sealed:rotate-keys --allow-pending").AssertSuccessful()
	assertCurrentDecrypts(t, current, finString(ctx, "SELECT account_number_encrypted FROM finance_accounts WHERE id = ?", account), protectedNumber)
	assertCurrentDecrypts(t, current, finString(ctx, "SELECT description FROM finance_entries WHERE id = ?", entry), "Descrição sigilosa")
	assertCurrentDecrypts(t, current, finString(ctx, "SELECT reversal_reason_encrypted FROM finance_entries WHERE id = ?", reversal), "Motivo da chave antiga")
}

func seedOldKeyFinance(t *testing.T, firm *tests.Firm, admin *tests.Member, old *crypt.Encrypter) (int64, int64) {
	t.Helper()
	ctx := firm.Client.Context()
	account, err := db.SelectOne[int64](ctx, `INSERT INTO finance_accounts (firm_id, kind, name, account_number_encrypted,
		account_number_last4, opened_on) VALUES (?, 'banco', 'Conta protegida', ?, '9012', '2027-04-01') RETURNING id`,
		firm.Model.ID, old.EncryptString(protectedNumber))
	if err != nil {
		t.Fatal(err)
	}
	entry, err := db.SelectOne[int64](ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
		occurred_on, competence_month, description, created_by) VALUES (?, ?, ?, 125, 'entrada', '2027-04-02', '2027-04-01', ?, ?) RETURNING id`,
		firm.Model.ID, account, firm.FinanceCategory("honorarios_contratuais"), old.EncryptString("Descrição sigilosa"), admin.Membership.ID)
	if err != nil {
		t.Fatal(err)
	}

	return account, entry
}

func assertMaskedPage(t *testing.T, firm *tests.Firm, admin *tests.Member) {
	t.Helper()
	page := admin.Client().Get(financePath).AssertOK()
	tests.AssertInertia(t, page, "Erp/Finance/Index", map[string]any{
		"accounts.0.account_number_last4": "9012", "accounts.0.account_number_present": true, "entries.0.description": "Descrição sigilosa",
	})
	if strings.Contains(string(page.Body), protectedNumber) {
		t.Fatal("the full account number reached the page")
	}
	raw := finString(firm.Client.Context(), "SELECT description FROM finance_entries WHERE firm_id = ? LIMIT 1", firm.Model.ID)
	if strings.Contains(raw, "Descrição") || !strings.HasPrefix(raw, "eyJpdiI6") {
		t.Fatalf("description is not stored encrypted: %q", raw)
	}
}

func reverseWithOldReason(t *testing.T, firm *tests.Firm, admin *tests.Member, old *crypt.Encrypter, entry int64) int64 {
	t.Helper()
	ctx := firm.Client.Context()
	reversal, err := finance.ReverseEntry(ctx, firm.Model.ID, entry, "Motivo da chave antiga", admin.Membership.ID, admin.User.ID, "2027-04-03")
	if err != nil {
		t.Fatal(err)
	}
	err = db.Transaction(ctx, func(ctx context.Context) error {
		finExec(t, ctx, "SELECT set_config('actaz.finance_description_rotation', 'on', true)")
		finExec(t, ctx, "UPDATE finance_entries SET reversal_reason_encrypted = ? WHERE firm_id = ? AND id = ?",
			old.EncryptString("Motivo da chave antiga"), firm.Model.ID, reversal)

		return nil
	})
	if err != nil {
		t.Fatal(err)
	}

	return reversal
}

func assertShortNumberMasked(t *testing.T, firm *tests.Firm, admin *tests.Member) {
	t.Helper()
	_, err := finance.CreateAccount(firm.Client.Context(), firm.Model.ID, finance.NewAccount{
		Kind: "banco", Name: "Conta curta", AccountNumber: ptr("12345"), OpenedOn: "2027-04-01", AuditUserID: admin.User.ID,
	})
	if err != nil {
		t.Fatal(err)
	}
	page := admin.Client().Get(financePath).AssertOK()
	tests.AssertInertia(t, page, "Erp/Finance/Index", map[string]any{"accounts.0.account_number_present": true, "accounts.0.account_number_last4": nil})
	if strings.Contains(string(page.Body), "12345") {
		t.Fatal("a short account number reached the page")
	}
}

func assertFailedFormKeepsNumberOut(t *testing.T, firm *tests.Firm, admin *tests.Member) {
	t.Helper()
	res := admin.Client().WithoutRedirects().Post(financePath+"/contas", url.Values{
		"kind": {"invalido"}, "name": {"Conta que falhou"}, "account_number": {protectedNumber},
		"opening_balance_brl": {"0,00"}, "opened_on": {"2027-04-01"},
	})
	finRedirected(t, res)
	if strings.Contains(string(res.Body), protectedNumber) {
		t.Fatal("the account number was echoed back after a failed form")
	}
	csv := admin.Client().Get(financePath + "/livro-caixa.csv?from=2027-04&until=2027-04").AssertOK()
	if strings.Contains(string(csv.Body), protectedNumber) {
		t.Fatal("the account number reached the cash book CSV")
	}
}
