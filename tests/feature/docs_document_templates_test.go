package feature_test

import (
	"context"
	"net/http"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/doctemplates"
	"github.com/luisfelipeluis49/actaz/support/sealed"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestClauseVersionsAreImmutableAndStaleTabsGet409(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	clauseID := createTestClause(t, firm, admin, "Foro de teste", "Foro da comarca de São Paulo.")

	admin.Client().WithoutRedirects().PostJSON(clauseVersionsURL(clauseID), map[string]any{
		"expected_revision": 0, "category": "foro", "title": "Foro de teste", "body": "Outro texto.", "tags": "teste",
	}).AssertStatus(http.StatusConflict)
	admin.Client().WithoutRedirects().PostJSON(clauseVersionsURL(clauseID), map[string]any{
		"expected_revision": 1, "category": "foro", "title": "Foro de teste", "body": "Foro da comarca de Campinas.",
		"tags": "teste", "change_note": "ajuste de comarca",
	}).AssertFound()

	assertClauseHistoryAppendOnly(t, firm, clauseID)
}

func assertClauseHistoryAppendOnly(t *testing.T, firm *tests.Firm, clauseID int64) {
	t.Helper()
	n := countTableRows(t, firm, "SELECT count(*) FROM document_clause_versions WHERE firm_id = ? AND clause_id = ?", firm.Model.ID, clauseID)
	if n != 2 {
		t.Fatalf("expected 2 versions, got %d", n)
	}
	if _, err := db.Exec(firm.Client.Context(), "UPDATE document_clause_versions SET body = 'alterado' WHERE clause_id = ?", clauseID); err == nil {
		t.Fatal("clause version history must be append-only")
	}
}

func TestPublishAndUnpublishFollowRevisionsAndKeepHistory(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	tmplID := createTestTemplate(t, firm, admin, "Declaração simples", "other", false, "Declaro que {{cliente.nome}} é cliente do escritório.")
	verID := latestTemplateVersionID(t, firm, tmplID)

	admin.Client().WithoutRedirects().PostJSON(templateActionURL(tmplID, "publicar"), map[string]any{"expected_revision": 0, "version_id": verID}).AssertStatus(http.StatusConflict)
	admin.Client().WithoutRedirects().PostJSON(templateActionURL(tmplID, "publicar"), map[string]any{"expected_revision": 1, "version_id": verID}).AssertFound()
	tests.JSON(admin.Client()).PostJSON(templateActionURL(tmplID, "publicar"), map[string]any{"expected_revision": 2, "version_id": verID}).AssertUnprocessable()
	admin.Client().WithoutRedirects().PostJSON(templateActionURL(tmplID, "despublicar"), map[string]any{"expected_revision": 2}).AssertFound()
	tests.JSON(admin.Client()).PostJSON(templateActionURL(tmplID, "despublicar"), map[string]any{"expected_revision": 3}).AssertUnprocessable()

	if history := countTableRows(t, firm, "SELECT count(*) FROM document_template_publications WHERE firm_id = ? AND template_id = ?", firm.Model.ID, tmplID); history != 2 {
		t.Fatalf("expected 2 publication rows, got %d", history)
	}
}

func TestSavedTemplatesRejectUnknownFieldsRecursionAndOversize(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()

	tests.JSON(admin.Client()).PostJSON(templatesPath, map[string]any{
		"name": "Campo inventado", "document_type": "other", "source": "Olá {{cliente.senha}}",
	}).AssertUnprocessable()
	tests.JSON(admin.Client()).PostJSON(templatesPath, map[string]any{
		"name": "Texto grande", "document_type": "other", "source": strings.Repeat("a", 70_000),
	}).AssertUnprocessable()
	tests.JSON(admin.Client()).PostJSON(templatesPath+"/clausulas", map[string]any{
		"category": "foro", "title": "Recursiva", "body": "Veja {{clausula:1}}",
	}).AssertUnprocessable()
	admin.Client().WithoutRedirects().PostJSON(templatesPath, map[string]any{
		"name": "Texto com marcação", "document_type": "other", "source": "<script>alert(1)</script> {{cliente.nome}}",
	}).AssertFound()
}

func TestGenerationResolvesGatesSealedCasesRecordsVersionsAndIsIdempotent(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin, colab, supervised := firm.Admin(), firm.Staff(), firm.Supervised()
	contact := firm.Contact(func(c *models.Contact) { c.Name = "Maria Teste" })
	setContactTaxDoc(t, firm, contact.ID, "12345678901")
	c := createConfidentialFeeCase(firm, admin, contact.ID)
	clauseID := createTestClause(t, firm, admin, "Honorários de teste", "Honorários de {{honorarios.contratados}}.")
	tmplID := createPublishedTemplate(t, firm, admin, "Contrato de teste", "contract", false,
		"Cliente: {{cliente.nome}}, CPF {{cliente.documento}}. {{clausula:"+int64Str(clauseID)+"}}")

	admin.Client().Get(templateActionURL(tmplID, "gerar") + "?legal_case_id=" + int64Str(c.ID) + "&contact_id=" + int64Str(contact.ID)).AssertOK()
	assertDraftGenerationAndIdempotency(t, firm, admin, supervised, tmplID, c.ID, contact.ID)
	assertSealedAndForbiddenGeneration(t, firm, admin, colab, supervised, tmplID, contact.ID)
}

func createConfidentialFeeCase(firm *tests.Firm, admin *tests.Member, contactID int64) models.LegalCase {
	return firm.Case(func(lc *models.LegalCase) {
		lc.Title, lc.ResponsibleUserID, lc.ContactID = "Processo confidencial", &admin.User.ID, &contactID
		lc.ConfidentialityLevel = models.LevelConfidential
		fee := int64(150_000)
		lc.ContractedFeeCents = &fee
	})
}

func assertDraftGenerationAndIdempotency(t *testing.T, firm *tests.Firm, admin, supervised *tests.Member, tmplID, caseID, contactID int64) {
	t.Helper()
	reqID := "req-contrato-0001"
	admin.Client().WithoutRedirects().PostJSON(templateActionURL(tmplID, "gerar"), map[string]any{
		"request_id": reqID, "legal_case_id": caseID, "contact_id": contactID,
	}).AssertFound()
	assertOneConfidentialDraft(t, firm, caseID)
	assertGeneratedVaultDoc(t, firm, reqID)
	admin.Client().WithoutRedirects().PostJSON(templateActionURL(tmplID, "gerar"), map[string]any{
		"request_id": reqID, "legal_case_id": caseID, "contact_id": contactID,
	}).AssertFound()
	if total := countTableRows(t, firm, "SELECT count(*) FROM vault_documents WHERE firm_id = ? AND legal_case_id = ?", firm.Model.ID, caseID); total != 1 {
		t.Fatalf("idempotent retry created %d drafts", total)
	}
	supervised.Client().PostJSON(templateActionURL(tmplID, "gerar"), map[string]any{"request_id": reqID, "contact_id": contactID}).AssertNotFound()
}

func assertOneConfidentialDraft(t *testing.T, firm *tests.Firm, caseID int64) {
	t.Helper()
	drafts := countTableRows(t, firm, `SELECT count(*) FROM vault_documents
		WHERE firm_id = ? AND legal_case_id = ? AND lifecycle_state = 'rascunho' AND confidentiality_level = 'confidencial'`, firm.Model.ID, caseID)
	if drafts != 1 {
		t.Fatalf("expected 1 confidential draft, got %d", drafts)
	}
}

func assertGeneratedVaultDoc(t *testing.T, firm *tests.Firm, reqID string) {
	t.Helper()
	gen, err := model.Query[models.DocumentGeneration]().WhereEq("firm_id", firm.Model.ID).WhereEq("request_id", reqID).First(firm.Client.Context())
	if err != nil || gen.VaultDocumentID == nil {
		t.Fatalf("load generation: %v", err)
	}
	doc, err := model.Query[models.VaultDocument]().WhereEq("firm_id", firm.Model.ID).WhereEq("id", *gen.VaultDocumentID).First(firm.Client.Context())
	if err != nil {
		t.Fatalf("load vault doc: %v", err)
	}
	if doc.MimeType != "application/pdf" || doc.LifecycleState != models.StateRascunho {
		t.Fatalf("unexpected doc mime=%s state=%s", doc.MimeType, doc.LifecycleState)
	}
	if !strings.HasPrefix(gen.ClauseVersionIDs, "[") {
		t.Fatalf("expected JSON clause_version_ids, got %q", gen.ClauseVersionIDs)
	}
}

func assertSealedAndForbiddenGeneration(t *testing.T, firm *tests.Firm, admin, colab, supervised *tests.Member, tmplID, contactID int64) {
	t.Helper()
	sealedCase := createSealedTestCase(t, firm, admin, contactID)
	numberedID := createPublishedTemplate(t, firm, admin, "Petição de teste", "petition", false, "Processo {{processo.numero}} para {{cliente.nome}}.")
	tests.JSON(admin.Client()).PostJSON(templateActionURL(numberedID, "gerar"), map[string]any{
		"request_id": "req-sigiloso-0001", "legal_case_id": sealedCase.ID, "contact_id": contactID,
	}).AssertUnprocessable()
	if n := countTableRows(t, firm, "SELECT count(*) FROM vault_documents WHERE firm_id = ? AND legal_case_id = ?", firm.Model.ID, sealedCase.ID); n != 0 {
		t.Fatalf("expected 0 drafts for sealed case without typed value, got %d", n)
	}

	foreignCase := firm.Another().Case()
	admin.Client().Get(templateActionURL(tmplID, "gerar") + "?legal_case_id=" + int64Str(foreignCase.ID)).AssertNotFound()
	colab.Client().Get(templateActionURL(tmplID, "gerar")).AssertForbidden()
	restrictedID := createPublishedTemplate(t, firm, admin, "Restrito de teste", "other", true, "Texto restrito para {{cliente.nome}}.")
	supervised.Client().Get(templateActionURL(restrictedID, "gerar")).AssertForbidden()
}

func createPublishedTemplate(t *testing.T, firm *tests.Firm, actor *tests.Member, name, docType string, restricted bool, source string) int64 {
	t.Helper()
	tmplID := createTestTemplate(t, firm, actor, name, docType, restricted, source)
	verID := latestTemplateVersionID(t, firm, tmplID)
	if err := doctemplates.Publish(firm.Client.Context(), firm.Model.ID, actor.User.ID, tmplID, 1, verID); err != nil {
		t.Fatalf("Publish: %v", err)
	}

	return tmplID
}

func TestStarterContentLoadsOnceAndIsMarked(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	first, err := doctemplates.Load(firm.Client.Context(), firm.Model.ID, admin.User.ID)
	if err != nil || first.ClausesCreated != 5 || first.TemplatesCreated != 2 {
		t.Fatalf("unexpected starter report: %+v, err=%v", first, err)
	}
	second, err := doctemplates.Load(firm.Client.Context(), firm.Model.ID, admin.User.ID)
	if err != nil || second != (doctemplates.StarterReport{}) {
		t.Fatalf("second load should be idempotent, got %+v, err=%v", second, err)
	}
	unmarked := countTableRows(t, firm, `SELECT count(*) FROM document_template_versions v
		JOIN document_templates t ON t.id = v.template_id
		WHERE t.firm_id = ? AND t.name LIKE 'Modelo inicial: %'
		  AND (v.change_note IS NULL OR v.change_note <> 'modelo inicial: revisar antes do uso')`, firm.Model.ID)
	if unmarked != 0 {
		t.Fatalf("expected 0 unmarked starter versions, got %d", unmarked)
	}
}

func TestDocumentTemplateModulesMakeNoModelOrAgentCalls(t *testing.T) {
	t.Parallel()
	dir := filepath.Join("..", "..", "services", "doctemplates")
	entries, err := os.ReadDir(dir)
	if err != nil {
		t.Fatalf("ReadDir: %v", err)
	}
	forbidden := []string{"gemini", "openai", "llm", "agents.", "services/agents", "agent_runtime", "rag.", "support/rag", "anthropic"}
	scanned := scanDocTemplateSources(t, dir, entries, forbidden)
	if scanned < 6 {
		t.Fatalf("expected at least 6 doctemplate files scanned, got %d", scanned)
	}
}

func scanDocTemplateSources(t *testing.T, dir string, entries []os.DirEntry, forbidden []string) int {
	t.Helper()
	scanned := 0
	for _, entry := range entries {
		if filepath.Ext(entry.Name()) != ".go" || strings.HasSuffix(entry.Name(), "_test.go") {
			continue
		}
		scanned++
		checkNoForbiddenTokens(t, filepath.Join(dir, entry.Name()), forbidden)
	}

	return scanned
}

func checkNoForbiddenTokens(t *testing.T, path string, forbidden []string) {
	t.Helper()
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("ReadFile %s: %v", path, err)
	}
	lower := strings.ToLower(string(raw))
	for _, token := range forbidden {
		if strings.Contains(lower, token) {
			t.Fatalf("%s must not reference %q", path, token)
		}
	}
}

func TestVaultDisposalAndKeyRotationScrubGeneratedValues(t *testing.T) {
	// Serial: rotation disables triggers (table locks) and would deadlock parallel tests.
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	contact := firm.Contact(func(c *models.Contact) { c.Name = "Cliente Apagável" })
	tmplID := createPublishedTemplate(t, firm, admin, "Declaração de cliente", "other", false, "Declaro que {{cliente.nome}} é cliente do escritório.")

	for _, reqID := range []string{"req-erasure-0001", "req-disposal-0001"} {
		admin.Client().WithoutRedirects().PostJSON(templateActionURL(tmplID, "gerar"), map[string]any{"request_id": reqID, "contact_id": contact.ID}).AssertFound()
	}
	disposeDraftAndAssertScrubbed(t, firm, "req-disposal-0001")
	if _, err := sealed.Rotate(firm.Client.Context(), sealed.Options{}); err != nil {
		t.Fatalf("sealed.Rotate: %v", err)
	}
}

func disposeDraftAndAssertScrubbed(t *testing.T, firm *tests.Firm, reqID string) {
	t.Helper()
	vaultID, err := db.SelectOne[int64](firm.Client.Context(),
		"SELECT vault_document_id FROM document_generations WHERE firm_id = ? AND request_id = ?", firm.Model.ID, reqID)
	if err != nil {
		t.Fatalf("select vault_document_id: %v", err)
	}
	if err := db.Transaction(firm.Client.Context(), func(ctx context.Context) error {
		_, err := vault.EraseDocumentAndVersions(ctx, firm.Model.ID, vaultID)
		return err
	}); err != nil {
		t.Fatalf("EraseDocumentAndVersions: %v", err)
	}
	scrubbed := countTableRows(t, firm,
		"SELECT count(*) FROM document_generations WHERE firm_id = ? AND request_id = ? AND values_encrypted IS NULL AND scrubbed_at IS NOT NULL",
		firm.Model.ID, reqID)
	if scrubbed != 1 {
		t.Fatalf("expected disposed generation to be scrubbed, got %d", scrubbed)
	}
}

func int64Str(v int64) string {
	return strconv.FormatInt(v, 10)
}
