package feature_test

import (
	"context"
	"strings"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/support/exportguard"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestBookExcludesPersonalTransferAndThirdPartyCategoriesAndExportsCSV(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	finSetForm(t, ctx, firm.Model.ID, "autonomo_pf", "carne_leao")
	account := firm.FinanceAccount(admin, "Conta", 0)
	seedBookEntries(t, firm, admin, account)
	rows, err := finance.Book(ctx, firm.Model.ID, "2027-04", "2027-04")
	if err != nil || len(rows) != 1 || rows[0].CategoryCode != "honorarios_contratuais" || rows[0].TotalCents != "300" {
		t.Fatalf("book rows = %+v, %v", rows, err)
	}
	assertBookCSV(t, admin)
}

func assertBookCSV(t *testing.T, admin *tests.Member) {
	t.Helper()
	csv := admin.Client().Get(financePath+"/livro-caixa.csv?from=2027-04&until=2027-04").AssertOK().
		AssertHeaderContains("Content-Disposition", "livro-caixa.csv")
	text := string(csv.Body)
	if !strings.Contains(text, "honorarios_contratuais") || !strings.Contains(text, "TOTAL DE ENTRADAS") {
		t.Fatalf("csv lacks the fee row or totals: %s", text)
	}
	for _, hidden := range []string{"despesa_pessoal", "valores_terceiros", "transferencia_contas"} {
		if strings.Contains(text, hidden) {
			t.Fatalf("csv leaks %s", hidden)
		}
	}
}

func seedBookEntries(t *testing.T, firm *tests.Firm, admin *tests.Member, account int64) {
	t.Helper()
	ctx := firm.Client.Context()
	firm.FinanceEntry(admin, account, "honorarios_contratuais", "entrada", 100, func(e *finance.NewEntry) { e.OccurredOn = "2027-04-03" })
	firm.FinanceEntry(admin, account, "despesa_pessoal", "saida", 100, func(e *finance.NewEntry) { e.OccurredOn = "2027-04-03" })
	finExec(t, ctx, `INSERT INTO finance_entries(firm_id, account_id, category_id, amount_cents, direction, occurred_on, competence_month,
		description, created_by) VALUES (?, ?, ?, 100, 'entrada', '2027-04-03', '2027-04-01', 'plain', ?)`,
		firm.Model.ID, account, firm.FinanceCategory("valores_terceiros"), admin.Membership.ID)
	firm.FinanceEntry(admin, account, "honorarios_contratuais", "entrada", 200, func(e *finance.NewEntry) {
		e.OccurredOn, e.CompetenceMonth = "2027-04-20", "2027-03-01"
	})
	destination := firm.FinanceAccount(admin, "Destino do Livro", 0)
	_, err := finance.Transfer(ctx, firm.Model.ID, finance.NewTransfer{
		FromAccount: account, ToAccount: destination, AmountCents: 100, OccurredOn: "2027-04-03", CompetenceMonth: "2027-03-01",
		Description: "Transferência excluída", CreatedBy: admin.Membership.ID, AuditUserID: admin.User.ID,
	})
	if err != nil {
		t.Fatal(err)
	}
}

func TestActivityMetadataExcludesMoneyAndDescriptions(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	account, category := firm.FinanceAccount(admin, "Conta", 0), firm.FinanceCategory("honorarios_contratuais")
	body := finEntryBody(account, category, map[string]any{
		"amount_brl": "9.876.543,21", "direction": "entrada", "description": "Texto confidencial do lançamento",
	})
	finRedirected(t, admin.Client().WithoutRedirects().PostJSON(financePath+"/lancamentos", body))
	meta := finString(firm.Client.Context(), "SELECT metadata::text FROM activity_log WHERE firm_id = ? AND action = 'finance.entry.created'", firm.Model.ID)
	if strings.ReplaceAll(meta, " ", "") != `{"kind":"entrada"}` {
		t.Fatalf("entry audit metadata = %s", meta)
	}
}

func TestFinanceSettingsRollBackWhenTheAuditFails(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	ctx, id, actor := firm.Client.Context(), firm.Model.ID, int64(1<<62)
	before := finInt(ctx, "SELECT count(*) FROM finance_accounts WHERE firm_id = ?", id)
	_, err := finance.CreateAccount(ctx, id, finance.NewAccount{Kind: "banco", Name: "Não deve persistir", OpenedOn: "2027-04-01", AuditUserID: actor})
	if err == nil || finInt(ctx, "SELECT count(*) FROM finance_accounts WHERE firm_id = ?", id) != before {
		t.Fatalf("account creation must roll back with its audit: %v", err)
	}
	assertSettingsRollBack(t, firm, actor)
}

func assertSettingsRollBack(t *testing.T, firm *tests.Firm, actor int64) {
	t.Helper()
	ctx, id := firm.Client.Context(), firm.Model.ID
	if _, err := finance.CreateCategory(ctx, id, "rollback_category", "Não deve persistir", "despesa", actor); err == nil {
		t.Fatal("category creation must fail with its audit")
	}
	if finInt(ctx, "SELECT count(*) FROM finance_categories WHERE firm_id = ? AND code = 'rollback_category'", id) != 0 {
		t.Fatal("the category persisted")
	}
	assertUpdatesRollBack(t, firm, actor)
}

func assertUpdatesRollBack(t *testing.T, firm *tests.Firm, actor int64) {
	t.Helper()
	ctx, id := firm.Client.Context(), firm.Model.ID
	category := firm.FinanceCategory("honorarios_contratuais")
	if finance.UpdateCategory(ctx, id, category, "Nome não deve persistir", true, "receita", actor) == nil ||
		finString(ctx, "SELECT name FROM finance_categories WHERE id = ?", category) != "Honorários contratuais" {
		t.Fatal("category update must roll back")
	}
	if finance.UpdateFiscalProfile(ctx, id, "sociedade_unipessoal", "simples_nacional", "caixa", false, actor) == nil ||
		finString(ctx, "SELECT legal_form FROM firms WHERE id = ?", id) != "sociedade" {
		t.Fatal("fiscal profile update must roll back")
	}
	account := firm.FinanceAccount(firm.Admin(), "Conta com auditoria", 0)
	if finance.SetAccountActive(ctx, id, account, false, actor) == nil || finInt(ctx, "SELECT active::int FROM finance_accounts WHERE id = ?", account) != 1 {
		t.Fatal("account deactivation must roll back")
	}
}

func TestNewFirmsSeedTheirOwnFinanceCategories(t *testing.T) {
	t.Parallel()
	one := tests.NewFirm(t)
	two := one.Another()
	for _, firm := range []*tests.Firm{one, two} {
		ctx := firm.Client.Context()
		if n := finInt(ctx, "SELECT count(*) FROM finance_categories WHERE firm_id = ?", firm.Model.ID); n != 18 {
			t.Fatalf("categories = %d, want 18", n)
		}
		for _, code := range []string{"sucumbencia_pendente_rateio", "sucumbencia_devida_advogado"} {
			if finInt(ctx, "SELECT count(*) FROM finance_categories WHERE firm_id = ? AND code = ? AND nature = 'passivo_terceiros'", firm.Model.ID, code) != 1 {
				t.Fatalf("category %s is missing or has the wrong nature", code)
			}
		}
	}
}

func TestSettingsRouteForcesCashRecognitionForPF(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	finRedirected(t, admin.Client().WithoutRedirects().PatchJSON(financePath+"/configuracoes", map[string]any{
		"legal_form": "sociedade", "tax_regime": "lucro_real", "revenue_recognition": "caixa",
	}))
	assertRecognition(t, ctx, firm.Model.ID, "caixa")
	finRedirected(t, admin.Client().WithoutRedirects().PatchJSON(financePath+"/configuracoes", map[string]any{
		"legal_form": "autonomo_pf", "tax_regime": "carne_leao", "revenue_recognition": "competencia",
	}))
	assertRecognition(t, ctx, firm.Model.ID, "caixa")
	if finString(ctx, "SELECT legal_form FROM firms WHERE id = ?", firm.Model.ID) != "autonomo_pf" {
		t.Fatal("legal form was not saved")
	}
}

func TestPtBrParserAndLargeCentsAreExact(t *testing.T) {
	t.Parallel()
	for input, want := range map[string]int64{"1.234,56": 123_456, "1234": 123_400, "1,2": 120, "9.999.999.999,99": 999_999_999_999,
		"90.071.992.547.409,93": 9_007_199_254_740_993} {
		if got, ok := finance.ParseBRLCents(input); !ok || got != want {
			t.Fatalf("ParseBRLCents(%q) = %d, %v", input, got, ok)
		}
	}
	for _, bad := range []string{"1.23", "12.34,56", "1,234", "1,"} {
		if _, ok := finance.ParseBRLCents(bad); ok {
			t.Fatalf("ParseBRLCents(%q) must be refused", bad)
		}
	}
	assertLargeCentsStayExact(t)
}

func assertLargeCentsStayExact(t *testing.T) {
	t.Helper()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	firm.FinanceAccount(admin, "Saldo acima de 2^53", 9_007_199_254_740_993)
	tests.AssertInertia(t, admin.Client().Get(financePath).AssertOK(), "Erp/Finance/Index", map[string]any{
		"accounts.0.opening_balance_cents": "9007199254740993", "accounts.0.balance_cents": "9007199254740993",
	})
}

func TestCSVFormulaPrefixesAreNeutralized(t *testing.T) {
	t.Parallel()
	for _, prefix := range []string{"=", "+", "-", "@", "\t", "\r"} {
		if got, want := exportguard.Cell(prefix+"value"), `"'`+prefix+`value"`; got != want {
			t.Fatalf("Cell(%q) = %q, want %q", prefix, got, want)
		}
	}
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	account := firm.FinanceAccount(admin, "Conta CSV", 0)
	category, err := finance.CreateCategory(firm.Client.Context(), firm.Model.ID, "formula", "=2+2", "receita", admin.User.ID)
	if err != nil {
		t.Fatal(err)
	}
	firm.FinanceEntry(admin, account, "formula", "entrada", 100, func(e *finance.NewEntry) { e.CategoryID = category })
	csv := admin.Client().Get(financePath + "/livro-caixa.csv?from=2027-04&until=2027-04").AssertOK()
	if !strings.Contains(string(csv.Body), `"'=2+2"`) {
		t.Fatalf("csv does not neutralize the formula: %s", csv.Body)
	}
}

func TestInactiveAccountsRejectEntriesAndTransfers(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin, supervised := firm.Admin(), firm.Supervised()
	ctx := firm.Client.Context()
	inactive, active := firm.FinanceAccount(admin, "Inativa", 0), firm.FinanceAccount(admin, "Ativa", 0)
	original := firm.FinanceEntry(admin, inactive, "honorarios_contratuais", "entrada", 100)
	category := firm.FinanceCategory("honorarios_contratuais")
	if err := finance.SetAccountActive(ctx, firm.Model.ID, inactive, false, admin.User.ID); err != nil {
		t.Fatal(err)
	}
	if err := finance.UpdateCategory(ctx, firm.Model.ID, category, "Honorários contratuais", false, "receita", admin.User.ID); err != nil {
		t.Fatal(err)
	}
	assertInactiveRefused(t, firm, admin, inactive, active, category, original)
	tests.AssertForbidden(t, supervised.Client().Post(financePath+"/contas/"+finStr(inactive)+"/reativar", nil))
	assertReactivated(t, firm, admin, inactive, category)
}

func assertInactiveRefused(t *testing.T, firm *tests.Firm, admin *tests.Member, inactive, active, category, original int64) {
	t.Helper()
	ctx, id := firm.Client.Context(), firm.Model.ID
	in := finance.NewEntry{AccountID: inactive, CategoryID: category, AmountCents: 100, Direction: "entrada", OccurredOn: "2027-04-01",
		CompetenceMonth: "2027-04-01", Description: "Conta inativa", CreatedBy: admin.Membership.ID, AuditUserID: admin.User.ID}
	if _, err := finance.CreateEntry(ctx, id, in); err == nil {
		t.Fatal("an inactive account must refuse entries")
	}
	if _, err := finance.ReverseEntry(ctx, id, original, "Ajuste após desativação", admin.Membership.ID, admin.User.ID, "2027-04-02"); err != nil {
		t.Fatalf("reversal must still work on an inactive account: %v", err)
	}
	_, err := finance.Transfer(ctx, id, finance.NewTransfer{FromAccount: active, ToAccount: inactive, AmountCents: 100, OccurredOn: "2027-04-01",
		CompetenceMonth: "2027-04-01", Description: "Conta inativa", CreatedBy: admin.Membership.ID, AuditUserID: admin.User.ID})
	if err == nil {
		t.Fatal("an inactive account must refuse transfers")
	}
}

func assertReactivated(t *testing.T, firm *tests.Firm, admin *tests.Member, inactive, category int64) {
	t.Helper()
	ctx, id := firm.Client.Context(), firm.Model.ID
	finRedirected(t, admin.Client().WithoutRedirects().Post(financePath+"/contas/"+finStr(inactive)+"/reativar", nil))
	if finInt(ctx, "SELECT active::int FROM finance_accounts WHERE firm_id = ? AND id = ?", id, inactive) != 1 {
		t.Fatal("the account was not reactivated")
	}
	action := finString(ctx, `SELECT action FROM activity_log WHERE firm_id = ? AND subject_type = 'FinanceAccount' AND subject_id = ? ORDER BY id DESC LIMIT 1`, id, inactive)
	meta := finString(ctx, `SELECT metadata::text FROM activity_log WHERE firm_id = ? AND subject_type = 'FinanceAccount' AND subject_id = ? ORDER BY id DESC LIMIT 1`, id, inactive)
	if action != "finance.account.reactivated" || meta != "{}" {
		t.Fatalf("reactivation audit = %s %s", action, meta)
	}
	if !finFails(ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on,
		competence_month, description, created_by) VALUES (?, ?, ?, 100, 'entrada', '2027-04-01', '2027-04-01', 'plain', ?)`,
		id, inactive, category, admin.Membership.ID) {
		t.Fatal("the database must refuse a plain-text description")
	}
}

func TestTransferNatureAndSeededCodesAreImmutable(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx, id := firm.Client.Context(), firm.Model.ID
	transfer, def := firm.FinanceCategory("transferencia_contas"), firm.FinanceCategory("software")
	if !finFails(ctx, "UPDATE finance_categories SET nature = 'despesa' WHERE firm_id = ? AND id = ?", id, transfer) {
		t.Fatal("the transfer nature must be immutable")
	}
	if !finFails(ctx, "UPDATE finance_categories SET code = 'software_editado' WHERE firm_id = ? AND id = ?", id, def) {
		t.Fatal("seeded codes must be immutable")
	}
	used := firm.FinanceCategory("honorarios_contratuais")
	firm.FinanceEntry(admin, firm.FinanceAccount(admin, "Conta categoria", 0), "honorarios_contratuais", "entrada", 100)
	if !finFails(ctx, "UPDATE finance_categories SET nature = 'despesa' WHERE firm_id = ? AND id = ?", id, used) {
		t.Fatal("the nature of a used category must be immutable")
	}
}

func TestReservedLiabilitiesRejectManualEntries(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx, id := firm.Client.Context(), firm.Model.ID
	account := firm.FinanceAccount(admin, "Conta de categoria reservada", 0)
	custom := finInt(ctx, `INSERT INTO finance_categories (firm_id, code, name, nature)
		VALUES (?, 'custom_client_fund_liability', 'Passivo personalizado de terceiros', 'passivo_terceiros') RETURNING id`, id)
	categories := []int64{custom}
	for _, code := range []string{"valores_terceiros", "honorarios_sucumbencia", "sucumbencia_pendente_rateio", "sucumbencia_devida_advogado"} {
		categories = append(categories, firm.FinanceCategory(code))
	}
	for _, category := range categories {
		_, err := finance.CreateEntry(ctx, id, finance.NewEntry{AccountID: account, CategoryID: category, AmountCents: 100, Direction: "saida",
			OccurredOn: "2027-04-01", CompetenceMonth: "2027-04-01", Description: "Entrada manual bloqueada", CreatedBy: admin.Membership.ID, AuditUserID: admin.User.ID})
		if err == nil || !strings.Contains(err.Error(), "category_id") && !strings.Contains(err.Error(), "reservada") {
			t.Fatalf("category %d must be reserved, got %v", category, err)
		}
	}
}

var _ = context.Background
var _ = db.Exec
