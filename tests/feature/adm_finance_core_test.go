package feature_test

import (
	"context"
	"testing"

	"github.com/luisfelipeluis49/actaz/tests"
)

func TestFiscalDefaultsAndRegimeChecksAreEnforcedByTheDatabase(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	ctx := firm.Client.Context()
	id := firm.Model.ID
	finSetRegime(t, ctx, id, "simples_nacional")
	assertRecognition(t, ctx, id, "caixa")
	finSetRegime(t, ctx, id, "lucro_presumido")
	assertRecognition(t, ctx, id, "caixa")
	finSetRegime(t, ctx, id, "lucro_real")
	assertRecognition(t, ctx, id, "competencia")
	assertCarneLeaoNeedsPF(t, firm)
}

func assertRecognition(t testing.TB, ctx context.Context, firmID int64, want string) {
	t.Helper()
	if got := finRecognition(ctx, firmID); got != want {
		t.Fatalf("revenue_recognition = %q, want %q", got, want)
	}
}

func assertCarneLeaoNeedsPF(t testing.TB, firm *tests.Firm) {
	t.Helper()
	ctx, id := firm.Client.Context(), firm.Model.ID
	if !finFails(ctx, "UPDATE firms SET tax_regime = 'carne_leao' WHERE id = ?", id) {
		t.Fatal("carne_leao must need autonomo_pf")
	}
	if !finFails(ctx, "UPDATE firms SET legal_form = 'autonomo_pf' WHERE id = ?", id) {
		t.Fatal("autonomo_pf must need carne_leao")
	}
	finExec(t, ctx, "UPDATE firms SET legal_form = 'autonomo_pf', tax_regime = 'carne_leao' WHERE id = ?", id)
	assertRecognition(t, ctx, id, "caixa")
	if !finFails(ctx, "UPDATE firms SET revenue_recognition = 'competencia' WHERE id = ?", id) {
		t.Fatal("PF must stay on cash recognition")
	}
	if !finFails(ctx, "UPDATE firms SET tax_regime = 'simples_nacional' WHERE id = ?", id) {
		t.Fatal("PF must keep carne_leao")
	}
}
