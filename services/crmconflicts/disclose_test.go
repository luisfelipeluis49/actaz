package crmconflicts_test

import (
	"context"
	"encoding/json"
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmconflicts"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestSealingAfterCandidateLoadRedactsBeforeDisclosure(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	ctx := firm.Client.Context()
	actor := firm.Lawyer()
	contact := firm.Contact()
	opp := firm.Opportunity(contact)
	name := "Companhia Acácia"
	c := firm.Case(func(lc *models.LegalCase) { lc.OpposingParty = &name })

	cid, sealed, candName, err := crmconflicts.LoadCaseOpponentCandidate(ctx, firm.Model.ID, contact.ID, c.ID-1)
	if err != nil || sealed || cid != c.ID {
		t.Fatalf("candidate load: cid=%d sealed=%v err=%v", cid, sealed, err)
	}
	sealCaseAfterLoad(t, ctx, &c, name)
	for _, redact := range []bool{false, true} {
		assertRedactedDisclosure(t, ctx, opp, actor.User.ID, cid, sealed, candName, name, redact)
	}
}

func sealCaseAfterLoad(t *testing.T, ctx context.Context, c *models.LegalCase, name string) {
	t.Helper()
	text := models.CaseText{Title: "Título protegido", OpposingParty: &name}
	if err := legalcase.WriteText(ctx, c, text, true); err != nil {
		t.Fatal(err)
	}
}

func assertRedactedDisclosure(t *testing.T, ctx context.Context, opp models.Opportunity, actorID, caseID int64, wasSealed bool, candName, secret string, redact bool) {
	t.Helper()
	scr, meta, err := crmconflicts.DiscloseHitsForTest(ctx, opp, actorID, caseID, wasSealed, candName, map[int64]bool{caseID: true}, redact)
	if err != nil {
		t.Fatal(err)
	}
	if !scr.Report.Unresolved || len(scr.Fingerprints) != 0 || len(scr.Report.SealedDisclosures) != 0 {
		t.Fatalf("unexpected screening: %+v", scr)
	}
	if meta["hits"] != 1 || meta["unresolved"] != 1 {
		t.Fatalf("unexpected meta: %+v", meta)
	}
	raw, _ := json.Marshal(scr.Report)
	if len(scr.Report.Hits) != 1 || scr.Report.Hits[0].Source != "sealed_case" || scr.Report.Hits[0].CaseID != nil || strings.Contains(string(raw), secret) {
		t.Fatalf("expected redacted sealed_case hit, got %s", raw)
	}
}
