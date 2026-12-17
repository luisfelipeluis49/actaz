package feature_test

import (
	"testing"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/services/crmdedupe"
	"github.com/luisfelipeluis49/actaz/services/crmretention"
	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/tests"
)

func linkedEntry(firm *tests.Firm, admin *tests.Member, contactID int64, cents int64) int64 {
	account := firm.FinanceAccount(admin, "Conta CRM", 0)

	return firm.FinanceEntry(admin, account, "honorarios_contratuais", "entrada", cents, func(e *finance.NewEntry) {
		e.ContactID, e.Description = &contactID, "Vínculo CRM"
	})
}

func TestContactMergeMovesTheFinanceEntryLink(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	source, target := firm.Contact(), firm.Contact()
	entry := linkedEntry(firm, admin, source.ID, 1500)
	if err := crmdedupe.Merge(ctx, admin.User.ID, firm.Model.ID, source.ID, target.ID); err != nil {
		t.Fatal(err)
	}
	if got := finInt(ctx, "SELECT contact_id FROM finance_entry_links WHERE firm_id = ? AND entry_id = ?", firm.Model.ID, entry); got != target.ID {
		t.Fatalf("linked contact = %d, want %d", got, target.ID)
	}
	if finInt(ctx, "SELECT count(*) FROM finance_entries WHERE firm_id = ? AND id = ?", firm.Model.ID, entry) != 1 {
		t.Fatal("the append-only entry must survive the merge")
	}
}

func seedLostOpportunity(t *testing.T, firm *tests.Firm, leadID int64) {
	t.Helper()
	finExec(t, firm.Client.Context(), `INSERT INTO opportunities (firm_id, contact_id, title, stage_id, status, lost_at, loss_reason)
		SELECT ?, ?, 'Atendimento encerrado', id, kind, '2027-04-01 12:00+00', 'preco'
		FROM funnel_stages WHERE firm_id = ? AND kind = 'lost' ORDER BY position LIMIT 1`, firm.Model.ID, leadID, firm.Model.ID)
}

func TestErasingALeadKeepsTheFinanceEntryAndRemovesTheLink(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	lead := firm.Contact()
	seedLostOpportunity(t, firm, lead.ID)
	entry := linkedEntry(firm, admin, lead.ID, 2200)
	if done, err := crmretention.RequestErasure(ctx, firm.Model.ID, lead.ID, admin.User.ID); err != nil || done {
		t.Fatalf("erasure must wait for the financial retention date: %v %v", done, err)
	}
	swept, err := crmretention.SweepFirm(ctx, firm.Model.ID, date.Date{Year: 2033, Month: 1, Day: 1})
	if err != nil || swept != 1 {
		t.Fatalf("sweep = %d, %v", swept, err)
	}
	if finInt(ctx, "SELECT count(*) FROM finance_entries WHERE firm_id = ? AND id = ?", firm.Model.ID, entry) != 1 ||
		finInt(ctx, "SELECT count(*) FROM finance_entry_links WHERE firm_id = ? AND entry_id = ?", firm.Model.ID, entry) != 0 {
		t.Fatal("the entry must stay and its contact link must go")
	}
}
