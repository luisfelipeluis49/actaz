package feature_test

import (
	"context"
	"strings"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestTitleActivityMetadataAndCSVFormulaEscape(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	id := firm.FinanceTitle(admin, "pagar", "aluguel", 2_500, "2027-04-01")
	cipher := finString(ctx, "SELECT description FROM finance_titles WHERE firm_id = ? AND id = ?", firm.Model.ID, id)
	if strings.Contains(cipher, "Título de teste") || !strings.HasPrefix(cipher, "eyJpdiI6") {
		t.Fatalf("the description is not sealed: %s", cipher)
	}
	meta := strings.ReplaceAll(finString(ctx, "SELECT metadata::text FROM activity_log WHERE firm_id = ? AND action = 'finance.title.created'", firm.Model.ID), " ", "")
	if meta != `{"kind":"pagar"}` {
		t.Fatalf("audit metadata = %s", meta)
	}
	firm.FinanceTitle(admin, "pagar", "aluguel", 100, "2027-04-02", func(n *finance.NewTitle) { n.Description = "=2+2" })
	csv := string(admin.Client().Get(titlesPath + ".csv?kind=pagar").AssertOK().Body)
	if !strings.Contains(csv, `"'=2+2"`) {
		t.Fatalf("formula not neutralized: %s", csv)
	}
}

// TestTitleDescriptionsRotateFromPreviousAppKey stays serial: it runs sealed:rotate-keys.
func TestTitleDescriptionsRotateFromPreviousAppKey(t *testing.T) {
	client, old, current := rotationClient(t, "aes-256-cbc")
	firm := tests.FirmIn(t, client)
	admin := firm.Admin()
	ctx := client.Context()
	id := firm.FinanceTitle(admin, "pagar", "aluguel", 2_500, "2027-04-01")
	if err := finance.CancelTitle(ctx, firm.Model.ID, id, "Motivo de cancelamento antigo", admin.User.ID); err != nil {
		t.Fatal(err)
	}
	if err := db.Transaction(ctx, func(ctx context.Context) error {
		return sealWithOldKey(ctx, firm.Model.ID, id, old.EncryptString("Descrição da chave antiga"), old.EncryptString("Motivo de cancelamento antigo"))
	}); err != nil {
		t.Fatal(err)
	}
	client.Command("sealed:rotate-keys --allow-pending").AssertSuccessful()
	assertCurrentDecrypts(t, current, finString(ctx, "SELECT description FROM finance_titles WHERE firm_id = ? AND id = ?", firm.Model.ID, id), "Descrição da chave antiga")
	assertCurrentDecrypts(t, current, finString(ctx, "SELECT cancellation_reason_encrypted FROM finance_titles WHERE firm_id = ? AND id = ?", firm.Model.ID, id), "Motivo de cancelamento antigo")
}

func sealWithOldKey(ctx context.Context, firmID, id int64, description, reason string) error {
	if _, err := db.Exec(ctx, "SELECT set_config('actaz.finance_title_description_rotation', 'on', true)"); err != nil {
		return err
	}
	_, err := db.Exec(ctx, "UPDATE finance_titles SET description = ?, cancellation_reason_encrypted = ? WHERE firm_id = ? AND id = ?", description, reason, firmID, id)

	return err
}
