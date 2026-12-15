// Package doctemplates serves the Modelos de Documentos & Cláusulas handlers (#66, ADR 0066).
package doctemplates

import (
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/doctemplates"
)

const indexPath = "/erp/juridico/modelos"

// ClauseForm validates POST /erp/juridico/modelos/clausulas.
type ClauseForm struct {
	Category   string  `json:"category"`
	Title      string  `json:"title"`
	Body       string  `json:"body"`
	Tags       *string `json:"tags"`
	AppliesTo  *string `json:"applies_to"`
	ChangeNote *string `json:"change_note"`
}

// Authorize checks `modelos.gerir` before validation.
func (ClauseForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDocumentTemplates())
}

// Rules validates clause creation fields.
func (c *ClauseForm) Rules() validation.Rules {
	return validation.For(c,
		rule.Field(&c.Category, rule.Required, rule.Max(40)),
		rule.Field(&c.Title, rule.Required, rule.Max(200)),
		rule.Field(&c.Body, rule.Required, rule.Max(20000)),
		rule.Field(&c.Tags, rule.Max(300)),
		rule.Field(&c.AppliesTo, rule.Max(120)),
		rule.Field(&c.ChangeNote, rule.Max(500)),
	)
}

// ClauseVersionForm validates POST /erp/juridico/modelos/clausulas/{id}/versoes.
type ClauseVersionForm struct {
	ExpectedRevision int64   `json:"expected_revision"`
	Category         string  `json:"category"`
	Title            string  `json:"title"`
	Body             string  `json:"body"`
	Tags             *string `json:"tags"`
	AppliesTo        *string `json:"applies_to"`
	ChangeNote       *string `json:"change_note"`
}

// Authorize checks `modelos.gerir` before validation.
func (ClauseVersionForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDocumentTemplates())
}

// Rules validates clause version fields.
func (c *ClauseVersionForm) Rules() validation.Rules {
	return validation.For(c,
		rule.Field(&c.Category, rule.Required, rule.Max(40)),
		rule.Field(&c.Title, rule.Required, rule.Max(200)),
		rule.Field(&c.Body, rule.Required, rule.Max(20000)),
		rule.Field(&c.Tags, rule.Max(300)),
		rule.Field(&c.AppliesTo, rule.Max(120)),
		rule.Field(&c.ChangeNote, rule.Max(500)),
	)
}

// ClauseActiveForm validates POST /erp/juridico/modelos/clausulas/{id}/ativo.
type ClauseActiveForm struct {
	ExpectedRevision int64 `json:"expected_revision"`
	Active           bool  `json:"active"`
}

// Authorize checks `modelos.gerir` before validation.
func (ClauseActiveForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDocumentTemplates())
}

// Rules validates clause active toggle input.
func (c *ClauseActiveForm) Rules() validation.Rules { return validation.For(c) }

// TemplateForm validates POST /erp/juridico/modelos.
type TemplateForm struct {
	Name         string  `json:"name"`
	DocumentType string  `json:"document_type"`
	Restricted   *bool   `json:"restricted"`
	Source       string  `json:"source"`
	ChangeNote   *string `json:"change_note"`
}

// Authorize checks `modelos.gerir` before validation.
func (TemplateForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDocumentTemplates())
}

// Rules validates template creation fields.
func (t *TemplateForm) Rules() validation.Rules {
	return validation.For(t,
		rule.Field(&t.Name, rule.Required, rule.Max(200)),
		rule.Field(&t.DocumentType, rule.Required, rule.Max(40)),
		rule.Field(&t.Source, rule.Required, rule.Max(65536)),
		rule.Field(&t.ChangeNote, rule.Max(500)),
	)
}

// TemplateVersionForm validates POST /erp/juridico/modelos/{id}/versoes.
type TemplateVersionForm struct {
	ExpectedRevision int64   `json:"expected_revision"`
	Name             string  `json:"name"`
	DocumentType     string  `json:"document_type"`
	Restricted       *bool   `json:"restricted"`
	Source           string  `json:"source"`
	ChangeNote       *string `json:"change_note"`
}

// Authorize checks `modelos.gerir` before validation.
func (TemplateVersionForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDocumentTemplates())
}

// Rules validates template version fields.
func (t *TemplateVersionForm) Rules() validation.Rules {
	return validation.For(t,
		rule.Field(&t.Name, rule.Required, rule.Max(200)),
		rule.Field(&t.DocumentType, rule.Required, rule.Max(40)),
		rule.Field(&t.Source, rule.Required, rule.Max(65536)),
		rule.Field(&t.ChangeNote, rule.Max(500)),
	)
}

// PublishForm validates POST /erp/juridico/modelos/{id}/publicar.
type PublishForm struct {
	ExpectedRevision int64 `json:"expected_revision"`
	VersionID        int64 `json:"version_id"`
}

// Authorize checks `modelos.gerir` before validation.
func (PublishForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDocumentTemplates())
}

// Rules validates template publish input.
func (p *PublishForm) Rules() validation.Rules { return validation.For(p) }

// RevisionForm validates POST /erp/juridico/modelos/{id}/despublicar.
type RevisionForm struct {
	ExpectedRevision int64 `json:"expected_revision"`
}

// Authorize checks `modelos.gerir` before validation.
func (RevisionForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDocumentTemplates())
}

// Rules validates revision-only input.
func (r *RevisionForm) Rules() validation.Rules { return validation.For(r) }

// GenerateQuery validates query params for GET /erp/juridico/modelos/{id}/gerar.
type GenerateQuery struct {
	LegalCaseID *int64 `json:"legal_case_id"`
	ContactID   *int64 `json:"contact_id"`
}

// Authorize checks `modelos.usar` before reading query params.
func (GenerateQuery) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.UseDocumentTemplates())
}

// Rules validates generation preview query params.
func (g *GenerateQuery) Rules() validation.Rules { return validation.For(g) }

// GenerateInput validates POST /erp/juridico/modelos/{id}/gerar.
type GenerateInput struct {
	RequestID   string  `json:"request_id"`
	LegalCaseID *int64  `json:"legal_case_id"`
	ContactID   *int64  `json:"contact_id"`
	ValuesJSON  *string `json:"values_json"`
}

// Authorize checks `modelos.usar` before validation.
func (GenerateInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.UseDocumentTemplates())
}

// Rules validates draft generation fields.
func (g *GenerateInput) Rules() validation.Rules {
	return validation.For(g,
		rule.Field(&g.RequestID, rule.Required, rule.Max(64)),
		rule.Field(&g.ValuesJSON, rule.Max(40000)),
	)
}

func toClauseInput(cat, title string, tags, appliesTo *string, body string, changeNote *string) svc.ClauseInput {
	return svc.ClauseInput{
		Category:   cat,
		Title:      title,
		Tags:       trimOrEmpty(tags),
		AppliesTo:  trimNonEmpty(appliesTo),
		Body:       body,
		ChangeNote: trimNonEmpty(changeNote),
	}
}

func trimOrEmpty(v *string) string {
	if v == nil {
		return ""
	}

	return strings.TrimSpace(*v)
}

func trimNonEmpty(v *string) *string {
	if v == nil {
		return nil
	}
	trimmed := strings.TrimSpace(*v)
	if trimmed == "" {
		return nil
	}

	return &trimmed
}
