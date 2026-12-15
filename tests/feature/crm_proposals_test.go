package feature_test

import (
	"encoding/json"
	"fmt"
	"net/url"
	"slices"
	"strings"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/fees"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestCedArt48AndEoabArts22To24aBlockMissingTermsAndOab(t *testing.T) {
	t.Parallel()
	env := newProposalEnv(t)
	prop := createDraftProposal(t, env.admin, env.opp)
	href := fmt.Sprintf("%s/%d", proposalBase(env.opp.ID), prop.ID)
	view := tests.Visit(env.admin.Client()).Get(href).AssertOK()
	tests.AssertInertia(t, view, "Erp/Crm/Proposals/Edit", nil)
	assertFindingsContainCodes(t, proposalFindings(t, view), fees.Block, []string{
		"oab", "object", "scope", "payment", "expenses", "court_costs", "settlement", "adjustment_termination", "fee_mode",
	})
	digest := view.Prop[string]("digest")
	sendProposal(env.admin, href, digest, []string{"minimum_unverified"}).AssertStatus(422)
	env.firm.Client.AssertDatabaseHas("proposals", db.Values{"id": prop.ID, "status": "draft"})
}

func TestCedArt48AndCcArt132IssueSnapshotConfirmationsAcceptanceAndRevision(t *testing.T) {
	t.Parallel()
	env := newProposalEnv(t)
	env.firm.Client.TravelTo(parseUTC(t, "2027-04-01T15:00:00Z"))
	env.admin.OAB("998881", "SP")
	prop := createDraftProposal(t, env.admin, env.opp)
	href := fmt.Sprintf("%s/%d", proposalBase(env.opp.ID), prop.ID)
	minID, _ := db.SelectOne[int64](env.firm.Client.Context(),
		`INSERT INTO seccional_fee_minimums (firm_id, uf, service, minimum_cents) VALUES (?, 'SP', 'Parecer', 120000) RETURNING id`, env.firm.Model.ID)
	env.admin.Client().WithoutRedirects().PatchJSON(href, map[string]any{"terms": cloneTerms(map[string]any{"minimum_id": minID})}).AssertRedirect(href)
	digest := tests.Visit(env.admin.Client()).Get(href).AssertOK().Prop[string]("digest")

	sendProposal(env.admin, href, digest, []string{}).AssertStatus(422)
	sendProposal(env.admin, href, digest, []string{"below_minimum"}).AssertRedirect(href)
	assertSentSnapshotAndRevision(t, env, prop.ID, href)
}

func assertSentSnapshotAndRevision(t *testing.T, env proposalEnv, propID int64, href string) {
	t.Helper()
	tests.AssertInertia(t, tests.Visit(env.admin.Client()).Get(href).AssertOK(), "Erp/Crm/Proposals/Show", map[string]any{
		"proposal.status": "sent", "proposal.valid_until": "2027-05-03",
	})
	assertConfirmationAndSentAudit(t, env, propID)
	env.admin.Client().PatchJSON(href, map[string]any{"terms": validProposalTerms()}).AssertStatus(422)
	tests.AssertInertia(t, tests.Visit(env.collaborator.Client()).Get(href).AssertOK(), "Erp/Crm/Proposals/Show", map[string]any{
		"audit": nil, "can_manage": false,
	})
	tests.AssertInertia(t, tests.Visit(env.collaborator.Client()).Get(href+"/imprimir").AssertOK(), "Erp/Crm/Proposals/Print", map[string]any{
		"parties.oab": "OAB/SP 998881",
	})
	acceptAndReviseProposal(t, env, propID, href)
}

func assertConfirmationAndSentAudit(t *testing.T, env proposalEnv, propID int64) {
	t.Helper()
	raw, _ := db.SelectOne[string](env.firm.Client.Context(),
		`SELECT jsonb_agg(metadata)::text FROM activity_log WHERE firm_id = ? AND user_id = ?
		 AND subject_id = ? AND action IN ('proposal.confirmed', 'proposal.sent')`, env.firm.Model.ID, env.admin.User.ID, propID)
	var entries []map[string]any
	if err := json.Unmarshal([]byte(raw), &entries); err != nil || len(entries) != 2 {
		t.Fatalf("metadata=%s err=%v", raw, err)
	}
	for _, entry := range entries {
		if entry["status"] != "sent" || int64(entry["proposal_id"].(float64)) != propID {
			t.Fatalf("unexpected audit entry: %+v", entry)
		}
	}
}

func acceptAndReviseProposal(t *testing.T, env proposalEnv, propID int64, href string) {
	t.Helper()
	autonomous := env.firm.Lawyer()
	env.firm.Client.TravelTo(parseUTC(t, "2027-05-03T22:00:00Z"))
	autonomous.Client().WithoutRedirects().PostJSON(href+"/aceitar", map[string]any{}).AssertRedirect(href)
	tests.AssertInertia(t, tests.Visit(env.admin.Client()).Get(href).AssertOK(), "Erp/Crm/Proposals/Show", map[string]any{
		"proposal.status": "accepted", "proposal.resolved_on": "2027-05-03",
	})
	env.admin.Client().WithoutRedirects().PostJSON(href+"/revisar", map[string]any{}).AssertRedirectContains(proposalBase(env.opp.ID) + "/")
	revised, err := model.Query[models.Proposal]().WhereEq("firm_id", env.firm.Model.ID).WhereEq("series_id", propID).First(env.firm.Client.Context())
	if err != nil || revised.Version != 2 || revised.Status != "draft" || revised.Issuance != nil {
		t.Fatalf("revised=%+v err=%v", revised, err)
	}
	tests.Visit(env.collaborator.Client()).Get(fmt.Sprintf("%s/%d", proposalBase(env.opp.ID), revised.ID)).AssertNotFound()
	env.admin.Client().PostJSON(href+"/revisar", map[string]any{}).AssertStatus(422)
}

func TestCcArts427428ExpireAfterLastLocalDayAndLogOnce(t *testing.T) {
	t.Parallel()
	env := newProposalEnv(t)
	env.admin.OAB("998881", "SP")
	env.firm.Client.TravelTo(parseUTC(t, "2027-04-01T15:00:00Z"))
	prop := createDraftProposal(t, env.admin, env.opp)
	href := fmt.Sprintf("%s/%d", proposalBase(env.opp.ID), prop.ID)
	env.admin.Client().WithoutRedirects().PatchJSON(href, map[string]any{"terms": validProposalTerms()}).AssertRedirect(href)
	digest := tests.Visit(env.admin.Client()).Get(href).Prop[string]("digest")
	sendProposal(env.admin, href, digest, []string{"minimum_unverified"}).AssertRedirect(href)
	assertExpiryWindowAndSingleLog(t, env, prop.ID, href)
}

func assertExpiryWindowAndSingleLog(t *testing.T, env proposalEnv, propID int64, href string) {
	t.Helper()
	for _, tc := range []struct{ ts, status string }{
		{"2027-05-04T02:59:59Z", "sent"},
		{"2027-05-04T03:00:00Z", "expired"},
		{"2027-05-04T23:59:59Z", "expired"},
	} {
		env.firm.Client.TravelTo(parseUTC(t, tc.ts))
		tests.AssertInertia(t, tests.Visit(env.collaborator.Client()).Get(href).AssertOK(), "Erp/Crm/Proposals/Show", map[string]any{"proposal.status": tc.status})
	}
	env.admin.Client().PostJSON(href+"/aceitar", map[string]any{}).AssertStatus(422)
	n, _ := db.SelectOne[int64](env.firm.Client.Context(),
		"SELECT count(*) FROM activity_log WHERE firm_id = ? AND subject_id = ? AND action = 'proposal.expired'", env.firm.Model.ID, propID)
	if n != 1 {
		t.Fatalf("expired logs = %d, want 1", n)
	}
}

func TestEoabArt1GatesPricingDraftsAndIssuanceAndHidesCrossFirmBeforeValidation(t *testing.T) {
	t.Parallel()
	env := newProposalEnv(t)
	base := proposalBase(env.opp.ID)
	prop := createDraftProposal(t, env.admin, env.opp)
	href := fmt.Sprintf("%s/%d", base, prop.ID)
	for _, staff := range []*tests.Member{env.collaborator, env.supervised} {
		assertStaffRestrictedFromProposals(t, staff, base, href)
	}
	assertCrossFirmProposalIDOR404(t, env, base, href, prop.ID)
}

func assertStaffRestrictedFromProposals(t *testing.T, staff *tests.Member, base, href string) {
	t.Helper()
	tests.AssertInertia(t, tests.Visit(staff.Client()).Get(base).AssertOK(), "Erp/Crm/Proposals/Index", map[string]any{"versions": []any{}})
	tests.Visit(staff.Client()).Get(href).AssertNotFound()
	tests.Visit(staff.Client()).Get(href + "/imprimir").AssertNotFound()
	tests.AssertForbidden(t, staff.Client().PostJSON(base+"/calculo", map[string]any{}))
	tests.AssertForbidden(t, staff.Client().PostJSON(base, map[string]any{"template_id": "invalid"}))
	tests.AssertForbidden(t, staff.Client().PostJSON(href+"/enviar", map[string]any{}))
	tests.AssertForbidden(t, staff.Client().PostJSON(href+"/aceitar", map[string]any{}))
	tests.AssertForbidden(t, staff.Client().Get(propMinimumsPath))
	tests.AssertForbidden(t, staff.Client().Get(propTemplatesPath))
}

func assertCrossFirmProposalIDOR404(t *testing.T, env proposalEnv, base, href string, localPropID int64) {
	t.Helper()
	foreign := env.firm.Another()
	fo := foreign.Opportunity(foreign.Contact())
	adm := env.admin.Client()
	adm.PostJSON(proposalBase(fo.ID), map[string]any{"template_id": "invalid"}).AssertNotFound()
	adm.PatchJSON(fmt.Sprintf("%s/%d", base, localPropID+1000), map[string]any{"terms": "invalid"}).AssertNotFound()
	fTpl, _ := db.SelectOne[int64](env.firm.Client.Context(),
		"INSERT INTO proposal_templates (firm_id, name, defaults) VALUES (?, 'Outro modelo', '') RETURNING id", foreign.Model.ID)
	adm.PostJSON(base, map[string]any{"template_id": fTpl, "pricing": "invalid"}).AssertNotFound()
	fMin, _ := db.SelectOne[int64](env.firm.Client.Context(),
		"INSERT INTO seccional_fee_minimums (firm_id, uf, service, minimum_cents) VALUES (?, 'SP', 'Outro serviço', 1000) RETURNING id", foreign.Model.ID)
	assertForeignPrintAndMinimum404(t, env, base, href, fo.ID, fTpl, fMin)
}

func assertForeignPrintAndMinimum404(t *testing.T, env proposalEnv, base, href string, foID, fTpl, fMin int64) {
	t.Helper()
	adm := env.admin.Client()
	fProp, _ := db.SelectOne[int64](env.firm.Client.Context(),
		`INSERT INTO proposals (firm_id, opportunity_id, created_by, terms, issuance, status, sent_on, valid_until)
		 VALUES (?, ?, ?, '', '', 'sent', '2027-04-01', '2027-05-03') RETURNING id`, env.firm.Another().Model.ID, foID, env.admin.User.ID)
	adm.Get(fmt.Sprintf("%s/%d/imprimir", base, fProp)).AssertNotFound()
	for _, u := range []string{fmt.Sprintf("%s/%d", propTemplatesPath, fTpl), fmt.Sprintf("%s/%d", propMinimumsPath, fMin)} {
		adm.PatchJSON(u, map[string]any{}).AssertNotFound()
		adm.DeleteJSON(u).AssertNotFound()
	}
	malformed := map[string]any{"minimum_id": fMin, "fee": "invalid"}
	adm.PostJSON(base, map[string]any{"pricing": malformed, "template_id": "invalid"}).AssertNotFound()
	adm.PostJSON(base+"/calculo", map[string]any{"terms": malformed}).AssertNotFound()
	adm.PatchJSON(href, map[string]any{"terms": malformed}).AssertNotFound()
}

func TestCedArts4850TemplateAndMinimumSettingsUseACopyAndCurrentReview(t *testing.T) {
	t.Parallel()
	env := newProposalEnv(t)
	env.admin.OAB("998881", "SP")
	adm := env.admin.Client().WithoutRedirects()
	adm.PostJSON(propTemplatesPath, map[string]any{"name": "Parecer", "terms": validProposalTerms()}).AssertRedirect(propTemplatesPath)
	tplID, _ := db.SelectOne[int64](env.firm.Client.Context(), "SELECT id FROM proposal_templates WHERE firm_id = ?", env.firm.Model.ID)
	adm.PatchJSON("/erp/crm/propostas/uf-padrao", map[string]any{"uf": "SP"}).AssertRedirect(propMinimumsPath)
	adm.PostJSON(propMinimumsPath, map[string]any{"uf": "SP", "service": "Parecer", "minimum_cents": 200000}).AssertRedirect(propMinimumsPath)
	minID, _ := db.SelectOne[int64](env.firm.Client.Context(), "SELECT id FROM seccional_fee_minimums WHERE firm_id = ?", env.firm.Model.ID)
	payload := map[string]any{"fee": map[string]any{"mode": "fixo", "fixed_cents": 100000}, "minimum_id": minID}
	env.admin.Client().PostJSON(proposalBase(env.opp.ID)+"/calculo", map[string]any{"terms": payload}).AssertOK().AssertJSONPath("findings.0.code", "below_minimum")
	adm.PostJSON(proposalBase(env.opp.ID), map[string]any{"template_id": tplID, "pricing": payload}).AssertRedirectContains(proposalBase(env.opp.ID) + "/")
	verifyTemplateCopySurvivesEditAndRejects(t, env, tplID, minID)
}

func verifyTemplateCopySurvivesEditAndRejects(t *testing.T, env proposalEnv, tplID, minID int64) {
	t.Helper()
	prop, _ := model.Query[models.Proposal]().WhereEq("firm_id", env.firm.Model.ID).WhereEq("opportunity_id", env.opp.ID).First(env.firm.Client.Context())
	href := fmt.Sprintf("%s/%d", proposalBase(env.opp.ID), prop.ID)
	digest := tests.Visit(env.admin.Client()).Get(href).AssertOK().AssertProp("terms.object", "Elaboração de parecer").
		AssertProp("terms.service_uf", "SP").Prop[string]("digest")
	env.admin.Client().WithoutRedirects().PatchJSON(fmt.Sprintf("%s/%d", propMinimumsPath, minID),
		map[string]any{"uf": "SP", "service": "Parecer", "minimum_cents": 210000}).AssertRedirect(propMinimumsPath)
	sendProposal(env.admin, href, digest, []string{"below_minimum"}).AssertStatus(422)
	digest = tests.Visit(env.admin.Client()).Get(href).AssertOK().Prop[string]("digest")
	sendProposal(env.admin, href, digest, []string{"below_minimum"}).AssertRedirect(href)
	assertTemplateUpdatePreservesPrintAndRejects(t, env, prop.ID, href, tplID)
}

func assertTemplateUpdatePreservesPrintAndRejects(t *testing.T, env proposalEnv, propID int64, href string, tplID int64) {
	t.Helper()
	before := tests.Visit(env.admin.Client()).Get(href + "/imprimir").AssertOK()
	edited := cloneTerms(map[string]any{"object": "Objeto alterado", "fee": map[string]any{"mode": "fixo", "fixed_cents": 900000}})
	env.admin.Client().WithoutRedirects().PatchJSON(fmt.Sprintf("%s/%d", propTemplatesPath, tplID),
		map[string]any{"name": "Parecer alterado", "terms": edited}).AssertRedirect(propTemplatesPath)
	after := tests.Visit(env.admin.Client()).Get(href + "/imprimir").AssertOK()
	for _, p := range []string{"terms.object", "parties.oab", "contractual_cents"} {
		if fmt.Sprint(before.Prop[any](p)) != fmt.Sprint(after.Prop[any](p)) {
			t.Fatalf("print prop %s drifted after template edit", p)
		}
	}
	env.admin.Client().WithoutRedirects().PostJSON(href+"/recusar", map[string]any{}).AssertRedirect(href)
	env.firm.Client.AssertDatabaseHas("activity_log", db.Values{"firm_id": env.firm.Model.ID, "action": "proposal.rejected", "subject_id": propID})
}

func TestProposalValidationDoesNotFlashFeePayloads(t *testing.T) {
	t.Parallel()
	env := newProposalEnv(t)
	path := proposalBase(env.opp.ID)
	env.admin.Client().From(path).Post(path, url.Values{
		"template_id":               {"invalid"},
		"pricing[fee][fixed_cents]": {"12345"},
		"terms[object]":             {"Private terms"},
	}).AssertRedirectBackWithErrors("template_id").
		AssertSessionMissingInput("terms").AssertSessionMissingInput("pricing")
}

func TestIssuanceAppliesGeminiExamplesAndRequiresClientAndSucumbenciaClause(t *testing.T) {
	t.Parallel()
	env := newProposalEnv(t)
	env.admin.OAB("998881", "SP")
	for _, tc := range []struct {
		bps, suc int64
		block    string
	}{
		{3000, 1_000_000, ""},
		{4500, 2_000_000, "quota_litis_limit"},
		{3000, 1_000_000, "sucumbencia"},
		{3000, 1_000_000, "client"},
	} {
		runGeminiIssuanceCase(t, env, tc.bps, tc.suc, tc.block)
	}
}

func runGeminiIssuanceCase(t *testing.T, env proposalEnv, bps, suc int64, block string) {
	t.Helper()
	prop := createDraftProposal(t, env.admin, env.opp)
	href := fmt.Sprintf("%s/%d", proposalBase(env.opp.ID), prop.ID)
	payload := cloneTerms(map[string]any{"fee": map[string]any{
		"mode": "exito", "percentage_bps": bps, "benefit_cents": 10_000_000, "sucumbencia_cents": suc, "success_in_money": true,
	}})
	if block == "client" {
		mustExecProposal(t, env.firm, "UPDATE contacts SET name = '' WHERE firm_id = ? AND id = ?", env.firm.Model.ID, env.opp.ContactID)
	}
	if block == "sucumbencia" {
		payload["sucumbencia"] = ""
		enc, _ := crypt.From(env.firm.Client.Context())
		sealed, _ := enc.Encrypt(payload)
		mustExecProposal(t, env.firm, "UPDATE proposals SET terms = ? WHERE firm_id = ? AND id = ?", sealed, env.firm.Model.ID, prop.ID)
	} else {
		env.admin.Client().WithoutRedirects().PatchJSON(href, map[string]any{"terms": payload}).AssertRedirect(href)
	}
	assertIssuanceBlockOrSend(t, env, prop.ID, href, block)
}

func assertIssuanceBlockOrSend(t *testing.T, env proposalEnv, propID int64, href, block string) {
	t.Helper()
	view := tests.Visit(env.admin.Client()).Get(href).AssertOK()
	blockers, warns := splitFindingCodes(proposalFindings(t, view))
	want := []string{}
	if block != "" {
		want = []string{block}
	}
	if !slices.Equal(blockers, want) {
		t.Fatalf("blockers=%v want=%v", blockers, want)
	}
	res := sendProposal(env.admin, href, view.Prop[string]("digest"), warns)
	if block != "" {
		res.AssertStatus(422)
		env.firm.Client.AssertDatabaseHas("proposals", db.Values{"id": propID, "status": "draft"})
		return
	}
	res.AssertRedirect(href)
	env.firm.Client.AssertDatabaseHas("proposals", db.Values{"id": propID, "status": "sent"})
}

func splitFindingCodes(findings []fees.Finding) (blockers, warns []string) {
	for _, f := range findings {
		switch f.Severity {
		case fees.Block:
			blockers = append(blockers, f.Code)
		case fees.Warn:
			warns = append(warns, f.Code)
		}
	}

	return blockers, warns
}

func TestRotatesProposalCiphertextAndRestoresIssuedVersionGuard(t *testing.T) {
	client, old, current := rotationClient(t, "aes-256-cbc")
	firm := tests.FirmIn(t, client)
	admin := firm.Admin()
	opp := firm.Opportunity(firm.Contact())
	pending := createDraftProposal(t, admin, opp)
	issued := createDraftProposal(t, admin, opp)
	terms, snapshot := validProposalTerms(), map[string]any{"review": map[string]any{"assessment": map[string]any{"contractual_cents": 100000}}}
	oldTerms, _ := old.Encrypt(terms)
	oldSnap, _ := old.Encrypt(snapshot)
	seedOldProposalsAndTemplate(t, firm, pending.ID, issued.ID, oldTerms, oldSnap)

	before, _ := model.Query[models.Proposal]().WhereEq("firm_id", firm.Model.ID).WhereEq("id", issued.ID).First(client.Context())
	client.Command("sealed:rotate-keys --allow-pending").AssertSuccessful()
	after, _ := model.Query[models.Proposal]().WhereEq("firm_id", firm.Model.ID).WhereEq("id", issued.ID).First(client.Context())
	if after.Status != before.Status || after.Version != before.Version {
		t.Fatalf("issued metadata drifted: %+v vs %+v", after, before)
	}
	assertRotatedProposalPayloads(t, firm, pending.ID, after, current, oldTerms)
}

func seedOldProposalsAndTemplate(t *testing.T, firm *tests.Firm, pendingID, issuedID int64, oldTerms, oldSnap string) {
	t.Helper()
	mustExecProposal(t, firm, "UPDATE proposals SET terms = ? WHERE firm_id = ? AND id IN (?, ?)", oldTerms, firm.Model.ID, pendingID, issuedID)
	mustExecProposal(t, firm, `UPDATE proposals SET issuance = ?, status = 'sent', sent_on = '2027-04-01', valid_until = '2027-05-03'
		WHERE firm_id = ? AND id = ?`, oldSnap, firm.Model.ID, issuedID)
	mustExecProposal(t, firm, "INSERT INTO proposal_templates (firm_id, name, defaults) VALUES (?, 'Parecer', ?)", firm.Model.ID, oldTerms)
}

func assertRotatedProposalPayloads(t *testing.T, firm *tests.Firm, pendingID int64, issuedAfter models.Proposal, current *crypt.Encrypter, oldTerms string) {
	t.Helper()
	ctx := firm.Client.Context()
	pendingTerms, _ := db.SelectOne[string](ctx, "SELECT terms FROM proposals WHERE firm_id = ? AND id = ?", firm.Model.ID, pendingID)
	tplDefaults, _ := db.SelectOne[string](ctx, "SELECT defaults FROM proposal_templates WHERE firm_id = ?", firm.Model.ID)
	for _, ct := range []string{pendingTerms, issuedAfter.Terms, tplDefaults} {
		if _, err := current.DecryptString(ct); err != nil {
			t.Fatalf("decrypt under new key failed: %v", err)
		}
	}
	if _, err := current.DecryptString(*issuedAfter.Issuance); err != nil {
		t.Fatalf("decrypt issuance under new key failed: %v", err)
	}
	if _, err := db.Exec(ctx, "UPDATE proposals SET terms = ? WHERE firm_id = ? AND id = ?", oldTerms, firm.Model.ID, issuedAfter.ID); err == nil || !strings.Contains(err.Error(), "issued proposal versions are immutable") {
		t.Fatalf("expected immutable trigger error, got %v", err)
	}
}
