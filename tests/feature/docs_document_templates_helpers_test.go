package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/doctemplates"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/tests"
)

const templatesPath = "/erp/juridico/modelos"

func createTestClause(t *testing.T, firm *tests.Firm, actor *tests.Member, title, body string) int64 {
	t.Helper()
	note := "inicial"
	id, err := doctemplates.CreateClause(firm.Client.Context(), firm.Model.ID, actor.User.ID, doctemplates.ClauseInput{
		Category: "foro", Title: title, Tags: "teste", Body: body, ChangeNote: &note,
	})
	if err != nil {
		t.Fatalf("CreateClause: %v", err)
	}

	return id
}

func createTestTemplate(t *testing.T, firm *tests.Firm, actor *tests.Member, name, docType string, restricted bool, source string) int64 {
	t.Helper()
	id, err := doctemplates.CreateTemplate(firm.Client.Context(), firm.Model.ID, actor.User.ID, doctemplates.TemplateInput{
		Name: name, DocumentType: docType, Restricted: restricted, Source: source,
	})
	if err != nil {
		t.Fatalf("CreateTemplate: %v", err)
	}

	return id
}

func latestTemplateVersionID(t *testing.T, firm *tests.Firm, templateID int64) int64 {
	t.Helper()
	id, err := db.SelectOne[int64](firm.Client.Context(),
		"SELECT id FROM document_template_versions WHERE firm_id = ? AND template_id = ? ORDER BY id DESC LIMIT 1",
		firm.Model.ID, templateID)
	if err != nil {
		t.Fatalf("latestTemplateVersionID: %v", err)
	}

	return id
}

func countTableRows(t *testing.T, firm *tests.Firm, query string, args ...any) int64 {
	t.Helper()
	n, err := db.SelectOne[int64](firm.Client.Context(), query, args...)
	if err != nil {
		t.Fatalf("countTableRows: %v", err)
	}

	return n
}

func setContactTaxDoc(t *testing.T, firm *tests.Firm, contactID int64, raw string) {
	t.Helper()
	enc, err := crypt.EncryptString(firm.Client.Context(), raw)
	if err != nil {
		t.Fatalf("EncryptString: %v", err)
	}
	if _, err := db.Exec(firm.Client.Context(),
		"UPDATE contacts SET tax_document_encrypted = ? WHERE firm_id = ? AND id = ?",
		enc, firm.Model.ID, contactID); err != nil {
		t.Fatalf("setContactTaxDoc: %v", err)
	}
}

func createSealedTestCase(t *testing.T, firm *tests.Firm, actor *tests.Member, contactID int64) models.LegalCase {
	t.Helper()
	c := firm.Case(func(lc *models.LegalCase) {
		lc.Title = "Processo sigiloso"
		lc.ResponsibleUserID = &actor.User.ID
		lc.ContactID = &contactID
		fee := int64(99_900)
		lc.ContractedFeeCents = &fee
	})
	if err := legalcase.Seal(firm.Client.Context(), &c, actor.User.ID); err != nil {
		t.Fatalf("legalcase.Seal: %v", err)
	}

	return c
}

func clauseVersionsURL(clauseID int64) string {
	return fmt.Sprintf("%s/clausulas/%d/versoes", templatesPath, clauseID)
}

func templateActionURL(templateID int64, action string) string {
	return fmt.Sprintf("%s/%d/%s", templatesPath, templateID, action)
}
