package feature_test

import (
	"slices"
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/services/crmdedupe"
	"github.com/luisfelipeluis49/actaz/services/crmretention"
	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestUndoAuditsExactMetadataAndCopiesBothTitleLinks(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	account := firm.FinanceAccount(admin, "Estorno com links", 0)
	contact, legalCase := firm.Contact(), firm.Case()
	title := firm.FinanceTitle(admin, "receber", "honorarios_contratuais", 2_000, "2027-03-01", func(n *finance.NewTitle) {
		n.ContactID, n.LegalCaseID = &contact.ID, &legalCase.ID
	})
	entry, err := firm.FinanceSettle(admin, title, account, [3]int64{2_000, 0, 0}, "2027-02-01")
	if err != nil {
		t.Fatal(err)
	}
	settlement := finSettlementID(ctx, firm.Model.ID, entry)
	reversal := finUndo(t, firm, admin, settlement, "2027-02-02")
	assertReversalLinks(t, firm, [3]int64{entry, reversal, settlement}, [2]int64{contact.ID, legalCase.ID})
	assertReversalAudit(t, firm, title, settlement, reversal)
}

func assertReversalAudit(t *testing.T, firm *tests.Firm, title, settlement, reversal int64) {
	t.Helper()
	meta := strings.ReplaceAll(finString(firm.Client.Context(), "SELECT metadata::text FROM activity_log WHERE firm_id = ? AND action = 'finance.title.settlement_reversed' AND subject_id = ?",
		firm.Model.ID, title), " ", "")
	want := `{"kind":"receber","settlement_id":` + finStr(settlement) + `,"reversal_entry_id":` + finStr(reversal) + `}`
	if meta != want && !sameJSONKeys(meta, want) {
		t.Fatalf("audit metadata = %s, want %s", meta, want)
	}
}

func assertReversalLinks(t *testing.T, firm *tests.Firm, ids [3]int64, links [2]int64) {
	t.Helper()
	ctx := firm.Client.Context()
	if finInt(ctx, "SELECT reverses_entry_id FROM finance_entries WHERE firm_id = ? AND id = ?", firm.Model.ID, ids[1]) != ids[0] {
		t.Fatal("the reversal must point at the settlement entry")
	}
	for i, column := range []string{"contact_id", "legal_case_id"} {
		if got := finInt(ctx, "SELECT "+column+" FROM finance_entry_links WHERE firm_id = ? AND entry_id = ?", firm.Model.ID, ids[1]); got != links[i] {
			t.Fatalf("reversal %s = %d", column, got)
		}
	}
}

// sameJSONKeys compares two compact JSON objects regardless of key order.
func sameJSONKeys(a, b string) bool {
	split := func(s string) []string {
		parts := strings.Split(strings.Trim(s, "{}"), ",")
		slices.Sort(parts)

		return parts
	}

	return strings.Join(split(a), "|") == strings.Join(split(b), "|")
}

func TestTitleLinksMoveOnMergeAndDisappearOnErasure(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	source, target := firm.Contact(), firm.Contact()
	linked := firm.FinanceTitle(admin, "receber", "honorarios_contratuais", 5_000, "2027-03-01", func(n *finance.NewTitle) { n.ContactID = &source.ID })
	if err := crmdedupe.Merge(ctx, admin.User.ID, firm.Model.ID, source.ID, target.ID); err != nil {
		t.Fatal(err)
	}
	if got := finInt(ctx, "SELECT contact_id FROM finance_title_links WHERE firm_id = ? AND title_id = ?", firm.Model.ID, linked); got != target.ID {
		t.Fatalf("merged contact = %d, want %d", got, target.ID)
	}
	assertErasureDropsOnlyTheContactLink(t, firm, admin)
}

func cancelAfterRefusedErasure(t *testing.T, firm *tests.Firm, admin *tests.Member, leadID, title int64) {
	t.Helper()
	ctx := firm.Client.Context()
	if done, err := crmretention.RequestErasure(ctx, firm.Model.ID, leadID, admin.User.ID); err != nil || done {
		t.Fatalf("erasure must wait while the title is open: %v %v", done, err)
	}
	if err := finance.CancelTitle(ctx, firm.Model.ID, title, "Contrato encerrado", admin.User.ID); err != nil {
		t.Fatal(err)
	}
}

func assertErasureDropsOnlyTheContactLink(t *testing.T, firm *tests.Firm, admin *tests.Member) {
	t.Helper()
	ctx := firm.Client.Context()
	lead, kept := firm.Contact(), firm.Case()
	seedLostOpportunity(t, firm, lead.ID)
	erased := firm.FinanceTitle(admin, "receber", "honorarios_contratuais", 5_000, "2027-03-01", func(n *finance.NewTitle) {
		n.ContactID, n.LegalCaseID = &lead.ID, &kept.ID
	})
	cancelAfterRefusedErasure(t, firm, admin, lead.ID, erased)
	if done, err := crmretention.RequestErasure(ctx, firm.Model.ID, lead.ID, admin.User.ID); err != nil || !done {
		t.Fatalf("erasure after cancelling = %v %v", done, err)
	}
	if finInt(ctx, "SELECT count(*) FROM finance_title_links WHERE firm_id = ? AND title_id = ? AND contact_id IS NULL AND legal_case_id = ?", firm.Model.ID, erased, kept.ID) != 1 {
		t.Fatal("only the contact must leave the title link")
	}
}
