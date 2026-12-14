package feature_test

import (
	"context"
	"encoding/json"
	"fmt"
	"sync"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/docvalidation"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

var minimalValPDF = []byte("%PDF-1.4\n1 0 obj<</Type/Catalog>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF")

type scriptedDocResult struct {
	comp docvalidation.Completion
	err  error
}

type scriptedDocProvider struct {
	mu        sync.Mutex
	requests  []docvalidation.CompletionRequest
	responses []scriptedDocResult
}

func newScriptedDocProvider(resps ...scriptedDocResult) *scriptedDocProvider {
	return &scriptedDocProvider{responses: resps}
}

func (p *scriptedDocProvider) Complete(_ context.Context, req docvalidation.CompletionRequest) (docvalidation.Completion, error) {
	p.mu.Lock()
	defer p.mu.Unlock()
	p.requests = append(p.requests, req)
	if len(p.responses) > 0 {
		next := p.responses[0]
		p.responses = p.responses[1:]
		return next.comp, next.err
	}

	return defaultDocCompletion(), nil
}

func (p *scriptedDocProvider) captured() []docvalidation.CompletionRequest {
	p.mu.Lock()
	defer p.mu.Unlock()

	return append([]docvalidation.CompletionRequest(nil), p.requests...)
}

func defaultDocCompletion() docvalidation.Completion {
	raw, _ := json.Marshal(map[string]any{
		"detected_kind": "comprovante_residencia", "legibility": "ok",
		"detected_issue_date": "2026-11-20", "detected_expiry_date": nil,
		"holder_name_matches": "match", "completeness": "complete",
		"confidence": "high", "issues": []string{},
		"summary": "Comprovante de residência legível e compatível.",
	})
	inTok, outTok, totTok := int64(120), int64(45), int64(165)
	finish, reqID := "completed", "req-doc-val-1"

	return docvalidation.Completion{
		Content: string(raw), Provider: "fake", Model: "fake-fast-v1", FinishReason: &finish, RequestID: &reqID,
		Usage: &docvalidation.TokenUsage{InputTokens: &inTok, OutputTokens: &outTok, TotalTokens: &totTok},
	}
}

func withValidationGemini() laraveltest.Option {
	return laraveltest.Env(map[string]string{
		"GEMINI_API_KEY": "synthetic-test-key", "GEMINI_PAID_SERVICES": "true",
	})
}

type docValFixture struct {
	firmA     *tests.Firm
	firmB     *tests.Firm
	adminA    *tests.Member
	staffA    *tests.Member
	adminB    *tests.Member
	contact   models.Contact
	legalCase models.LegalCase
}

func newDocValFixture(t *testing.T, enableAI bool, opts ...laraveltest.Option) docValFixture {
	t.Helper()

	allOpts := append([]laraveltest.Option{withVaultDisks()}, opts...)
	firmA, firmB := tests.TwoFirms(t, allOpts...)
	adminA, staffA, adminB := firmA.Admin(), firmA.Staff(), firmB.Admin()
	if enableAI {
		enableFirmErpAI(firmA, adminA.User.ID)
	}
	contact := seedDocValContact(firmA)
	legalCase := seedDocValCase(firmA, contact.ID)

	return docValFixture{firmA, firmB, adminA, staffA, adminB, contact, legalCase}
}

func seedDocValContact(firm *tests.Firm) models.Contact {
	return firm.Contact(func(c *models.Contact) {
		c.Name = "Maria Clara Oliveira"
		email, phone := "maria@cliente.com.br", "11999990000"
		c.Email, c.Phone = &email, &phone
	})
}

func seedDocValCase(firm *tests.Firm, contactID int64) models.LegalCase {
	return firm.Case(func(c *models.LegalCase) {
		c.ContactID = &contactID
		c.Title = "Ação de Cobrança"
		num := "1000222-33.2026.8.26.0100"
		c.CaseNumber = &num
	})
}

func enableFirmErpAI(firm *tests.Firm, adminID int64) {
	id := firm.Identity()
	id.TransferMechanism = tests.Text(models.TransferMechanismANPD)
	id.TransferDestinationCountries = tests.Text(models.DefaultWebsiteTransferDestination)
	id.ErpAIEnabled = true
	id.ErpAIConfirmedOn = tests.Text("2026-12-05")
	id.ErpAIConfirmedBy = &adminID
	firm.SetIdentity(id)
}

func createDocReq(t *testing.T, firm *tests.Firm, caseID, contactID, creatorID int64, label, kind string, maxAge *int32) models.DocumentRequirement {
	t.Helper()

	enc, err := crypt.EncryptString(firm.Client.Context(), label)
	if err != nil {
		t.Fatal(err)
	}
	row := models.DocumentRequirement{
		FirmID: firm.Model.ID, LegalCaseID: caseID, ContactID: contactID,
		LabelEncrypted: crypt.Encrypted[string]{Value: enc}, ExpectedKind: kind,
		MaxAgeDays: maxAge, Status: "pendente", CreatedByID: &creatorID,
	}

	return *tests.Insert(t, firm.Client, &row)
}

func createCaseDoc(t *testing.T, firm *tests.Firm, actor *tests.Member, caseID, contactID int64, title string) models.VaultDocument {
	t.Helper()

	return firm.VaultDocument(title, actor, minimalValPDF, func(in *vault.NewDocument) {
		in.LegalCaseID = &caseID
		in.ContactID = &contactID
		in.RecordUpload = true
	})
}

func validateReq(t *testing.T, firm *tests.Firm, actor *tests.Member, req *models.DocumentRequirement, doc *models.VaultDocument) docvalidation.ValidateDispatchOutcome {
	t.Helper()

	ctx := firm.Client.Context()
	geminiOn := services.From(ctx).Settings.Gemini.IsConfigured()
	out, err := docvalidation.Validate(ctx, geminiOn, &actor.User, req, doc)
	if err != nil {
		t.Fatalf("Validate: %v", err)
	}

	return out
}

func reloadReq(t *testing.T, firm *tests.Firm, reqID int64) models.DocumentRequirement {
	t.Helper()

	row, err := model.Find[models.DocumentRequirement](firm.Client.Context(), reqID)
	if err != nil {
		t.Fatal(err)
	}

	return row
}

func reqResults(t *testing.T, firm *tests.Firm, reqID int64) []models.DocumentValidationResult {
	t.Helper()

	rows, err := model.Query[models.DocumentValidationResult]().
		WhereEq("firm_id", firm.Model.ID).WhereEq("requirement_id", reqID).OrderBy("id").Get(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return rows
}

func reqPath(caseID int64, suffix string) string {
	return fmt.Sprintf("/erp/juridico/processos/%d/documentos-exigidos%s", caseID, suffix)
}

func seedCustomReqRow(t *testing.T, firm *tests.Firm, caseID, contactID int64, label, kind, status string, docID, reviewerID *int64, notes string) models.DocumentRequirement {
	t.Helper()

	ctx := firm.Client.Context()
	lblEnc, err := crypt.EncryptString(ctx, label)
	fatal(t, err)
	row := models.DocumentRequirement{
		FirmID: firm.Model.ID, LegalCaseID: caseID, ContactID: contactID, VaultDocumentID: docID,
		LabelEncrypted: crypt.Encrypted[string]{Value: lblEnc}, ExpectedKind: kind,
		Status: status, ReviewedByID: reviewerID,
	}
	if notes != "" {
		nEnc, e := crypt.EncryptString(ctx, notes)
		fatal(t, e)
		row.ReviewNotesEncrypted = &crypt.Encrypted[string]{Value: nEnc}
	}

	return *tests.Insert(t, firm.Client, &row)
}

func seedSimpleResult(t *testing.T, firm *tests.Firm, reqID, docID int64, actorID int64, summary string) models.DocumentValidationResult {
	t.Helper()

	ctx := firm.Client.Context()
	sumEnc, err := crypt.EncryptString(ctx, summary)
	fatal(t, err)
	issEnc, err := crypt.EncryptString(ctx, `["Dado"]`)
	fatal(t, err)
	d := date.Of(tests.At(t, "2026-01-10"))
	row := models.DocumentValidationResult{
		FirmID: firm.Model.ID, RequirementID: reqID, VaultDocumentID: docID, RequestedByID: &actorID,
		Outcome: "ok", DetectedKind: "rg_cnh", Legibility: "ok", DetectedIssueDate: &d,
		HolderNameMatches: "match", Completeness: "complete", Confidence: "high",
		IssuesJSONEncrypted: crypt.Encrypted[string]{Value: issEnc},
		SummaryEncrypted:    &crypt.Encrypted[string]{Value: sumEnc},
	}

	return *tests.Insert(t, firm.Client, &row)
}

func int32Ptr(v int32) *int32 { return &v }
