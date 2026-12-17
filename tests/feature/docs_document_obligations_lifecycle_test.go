package feature_test

import (
	"slices"
	"strings"
	"testing"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/obligations"
	"github.com/luisfelipeluis49/actaz/support/zone"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestObligationRenewalCreatesNextOccurrenceWithoutDrift(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	id, err := obligations.Create(ctx, firm.Model.ID, admin.User.ID, obligations.NewObligation{
		Kind: models.KindRenovacaoContrato, Title: "Aluguel do escritório",
		DueOn: obDate(t, "2028-01-31"), RecurrenceKind: models.RecurrenceMonthly, LeadDays: defaultObligationLeads,
	})
	if err != nil {
		t.Fatal(err)
	}
	second := mustRenew(t, firm, admin, id)
	third := mustRenew(t, firm, admin, second)
	due, err := db.SelectOne[string](ctx, "SELECT due_on::text FROM document_obligations WHERE firm_id = ? AND id = ?", firm.Model.ID, third)
	if err != nil || due != "2028-03-31" {
		t.Fatalf("got due %q (err=%v), want 2028-03-31", due, err)
	}
}

func mustRenew(t *testing.T, firm *tests.Firm, admin *tests.Member, id int64) int64 {
	t.Helper()
	next, err := obligations.Close(firm.Client.Context(), firm.Model.ID, admin.User.ID, id, 1, obligations.ClosingRenovada, nil, nil)
	if err != nil || next == nil {
		t.Fatalf("renewal of %d failed: id=%v err=%v", id, next, err)
	}

	return *next
}

func TestOneOffRenewalNeedsDateAndTerminalReplaysAreRejected(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	id := addObligation(t, firm, admin, "Renovar contrato de parceria", "2027-03-10", nil, nil)

	if _, err := obligations.Close(ctx, firm.Model.ID, admin.User.ID, id, 1, obligations.ClosingRenovada, nil, nil); err == nil {
		t.Fatal("expected error when one-off renewal has no next_due_on")
	}
	next := obDate(t, "2028-03-10")
	if _, err := obligations.Close(ctx, firm.Model.ID, admin.User.ID, id, 1, obligations.ClosingRenovada, nil, &next); err != nil {
		t.Fatalf("one-off renewal failed: %v", err)
	}
	if _, err := obligations.Close(ctx, firm.Model.ID, admin.User.ID, id, 2, obligations.ClosingCumprida, nil, nil); err == nil {
		t.Fatal("expected terminal replay to be rejected")
	}
}

func TestObligationStaleTabsAndSnoozeBoundsAreEnforced(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, colab := firm.Admin(), firm.Staff()
	ctx := firm.Client.Context()
	id := addObligation(t, firm, admin, "Certidão de regularidade", "2027-03-10", nil, nil)
	if _, err := obligations.Close(ctx, firm.Model.ID, admin.User.ID, id, 99, obligations.ClosingCumprida, nil, nil); err == nil {
		t.Fatal("expected stale revision error")
	}
	if _, err := obligations.Close(ctx, firm.Model.ID, admin.User.ID, id, 1, obligations.ClosingCancelada, nil, nil); err == nil {
		t.Fatal("expected cancel without reason error")
	}
	if err := obligations.Reassign(ctx, firm.Model.ID, admin.User.ID, id, 1, colab.User.ID); err != nil {
		t.Fatalf("reassign failed: %v", err)
	}
	assertSnoozeBounds(t, firm, admin, id)
}

func assertSnoozeBounds(t *testing.T, firm *tests.Firm, admin *tests.Member, id int64) {
	t.Helper()
	ctx := firm.Client.Context()
	today := date.TodayIn(ctx, zone.Location)
	if err := obligations.Snooze(ctx, firm.Model.ID, admin.User.ID, id, 2, today.AddDays(15), "Aguardando cartório"); err == nil {
		t.Fatal("expected >14d snooze error")
	}
	if err := obligations.Snooze(ctx, firm.Model.ID, admin.User.ID, id, 2, today.AddDays(3), ""); err == nil {
		t.Fatal("expected empty reason snooze error")
	}
	if err := obligations.Snooze(ctx, firm.Model.ID, admin.User.ID, id, 2, today.AddDays(3), "Aguardando cartório"); err != nil {
		t.Fatalf("valid snooze failed: %v", err)
	}
	if err := obligations.Snooze(ctx, firm.Model.ID, admin.User.ID, id, 2, today.AddDays(3), "x"); err == nil {
		t.Fatal("expected stale snooze error")
	}
}

func TestObligationVisibilityIsFirmScopedAndHidesSealedCaseRows(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	foreign := firm.Another()
	admin, autonomo := firm.Admin(), firm.Lawyer()
	addObligation(t, foreign, foreign.Admin(), "Obrigação de outra firma", "2027-03-10", nil, nil)
	sealed := firm.Case(func(c *models.LegalCase) {
		c.Title, c.IsSealed, c.StrictSeal, c.ResponsibleUserID = "Caso sigiloso de visibilidade", true, true, &autonomo.User.ID
	})
	addObligation(t, firm, admin, "Ligada ao caso sigiloso", "2027-03-10", &autonomo.User.ID, &sealed.ID)
	addObligation(t, firm, admin, "Obrigação da firma", "2027-03-12", nil, nil)
	if got := obligationTitles(t, firm, autonomo.User.ID); !slices.Equal(got, []string{"Obrigação da firma"}) {
		t.Fatalf("autonomo saw %v", got)
	}
	seenAdmin := obligationTitles(t, firm, admin.User.ID)
	if !slices.Contains(seenAdmin, "Ligada ao caso sigiloso") || slices.Contains(seenAdmin, "Obrigação de outra firma") {
		t.Fatalf("unexpected admin visibility: %v", seenAdmin)
	}
}

func obligationTitles(t *testing.T, firm *tests.Firm, userID int64) []string {
	t.Helper()
	views, err := obligations.ViewsFor(firm.Client.Context(), userID, firm.Model.ID)
	if err != nil {
		t.Fatal(err)
	}
	titles := make([]string, len(views))
	for i, v := range views {
		titles[i] = v.Title
	}

	return titles
}

func TestObligationKeyRotationKeepsTitlesEncryptedAtRest(t *testing.T) {
	// Serial: rotation disables triggers (table locks) and would deadlock parallel tests.
	client, old, current := rotationClient(t, "aes-256-cbc")
	firm := tests.FirmIn(t, client)
	id := addObligation(t, firm, firm.Admin(), "Título sensível do vencimento", "2027-03-10", nil, nil)
	if _, err := db.Exec(client.Context(), "UPDATE document_obligations SET title_encrypted = ? WHERE id = ?",
		old.EncryptString("Título sensível do vencimento"), id); err != nil {
		t.Fatal(err)
	}
	raw, err := db.SelectOne[string](client.Context(), "SELECT title_encrypted FROM document_obligations WHERE id = ?", id)
	if err != nil || strings.Contains(raw, "Título sensível") {
		t.Fatalf("title stored unencrypted or query failed: %q err=%v", raw, err)
	}
	client.Command("sealed:rotate-keys --allow-pending").AssertSuccessful()
	rotated, err := db.SelectOne[string](client.Context(), "SELECT title_encrypted FROM document_obligations WHERE id = ?", id)
	if err != nil {
		t.Fatal(err)
	}
	assertCurrentDecrypts(t, current, rotated, "Título sensível do vencimento")
}
