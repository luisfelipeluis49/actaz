package pages

import (
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/doctemplates"
)

// DocumentTemplateClauseRow is one clause row rendered on Erp/Law/DocumentTemplates.
type DocumentTemplateClauseRow struct {
	ID            int64   `json:"id"`
	Category      string  `json:"category"`
	Title         string  `json:"title"`
	Tags          string  `json:"tags"`
	AppliesTo     *string `json:"applies_to"`
	Active        bool    `json:"active"`
	Revision      int64   `json:"revision"`
	Body          *string `json:"body"`
	VersionNumber *int32  `json:"version_number"`
	Starter       bool    `json:"starter"`
}

// DocumentTemplateVersionRow is one version row in a template's version list.
type DocumentTemplateVersionRow struct {
	ID            int64   `json:"id"`
	VersionNumber int32   `json:"version_number"`
	Published     bool    `json:"published"`
	ChangeNote    *string `json:"change_note"`
}

// DocumentTemplateRow is one template row rendered on Erp/Law/DocumentTemplates.
type DocumentTemplateRow struct {
	ID                 int64                        `json:"id"`
	Name               string                       `json:"name"`
	DocumentType       string                       `json:"document_type"`
	Restricted         bool                         `json:"restricted"`
	Revision           int64                        `json:"revision"`
	PublishedVersionID *int64                       `json:"published_version_id"`
	Source             *string                      `json:"source"`
	Versions           []DocumentTemplateVersionRow `json:"versions"`
	Starter            bool                         `json:"starter"`
}

// DocumentTemplateFieldRow describes a merge field in the catalogue.
type DocumentTemplateFieldRow struct {
	Name   string `json:"name"`
	Label  string `json:"label"`
	Source string `json:"source"`
}

// DocumentTemplatesIndex is the props of `Erp/Law/DocumentTemplates`.
type DocumentTemplatesIndex struct {
	Firm          models.Firm                 `json:"firm"`
	Clauses       []DocumentTemplateClauseRow `json:"clauses"`
	Templates     []DocumentTemplateRow       `json:"templates"`
	Categories    []string                    `json:"categories"`
	DocumentTypes []string                    `json:"document_types"`
	Fields        []DocumentTemplateFieldRow  `json:"fields"`
	CanManage     bool                        `json:"can_manage"`
	CanGenerate   bool                        `json:"can_generate"`
}

// Component is the page file under resources/js/pages.
func (DocumentTemplatesIndex) Component() string { return "Erp/Law/DocumentTemplates" }

// DocumentTemplateGenerate is the props of `Erp/Law/DocumentTemplateGenerate`.
type DocumentTemplateGenerate struct {
	Firm          models.Firm                 `json:"firm"`
	TemplateID    int64                       `json:"template_id"`
	TemplateName  string                      `json:"template_name"`
	DocumentType  string                      `json:"document_type"`
	VersionNumber int32                       `json:"version_number"`
	Fields        []doctemplates.PreviewField `json:"fields"`
	Missing       []string                    `json:"missing"`
	CaseVisible   bool                        `json:"case_visible"`
	LegalCaseID   *int64                      `json:"legal_case_id"`
	ContactID     *int64                      `json:"contact_id"`
	RequestID     string                      `json:"request_id"`
}

// Component is the page file under resources/js/pages.
func (DocumentTemplateGenerate) Component() string { return "Erp/Law/DocumentTemplateGenerate" }
