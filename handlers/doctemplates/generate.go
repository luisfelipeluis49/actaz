package doctemplates

import (
	"encoding/json"
	"fmt"
	"strings"

	"github.com/google/uuid"
	"go.laravel.com/auth"
	"go.laravel.com/inertia"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/doctemplates"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// GenerateForm serves GET /erp/juridico/modelos/{id}/gerar.
func GenerateForm(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.UseDocumentTemplates()); err != nil {
		return web.Fail(err)
	}
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	q, err := r.Query[GenerateQuery]()
	if err != nil {
		return web.Fail(err)
	}

	return renderGeneratePage(r, id, q)
}

func renderGeneratePage(r *web.Request, id int64, q GenerateQuery) *web.Response {
	firm := *tenancy.CurrentFirm(r)
	preview, err := svc.PreviewDraft(r, models.CurrentUser(r), firm.ID, id, q.LegalCaseID, q.ContactID)
	if err != nil {
		return web.Fail(err)
	}
	page := pages.DocumentTemplateGenerate{
		Firm: firm, TemplateID: id, TemplateName: preview.Template.Name,
		DocumentType: preview.Template.DocumentType, VersionNumber: preview.Version.VersionNumber,
		Fields: preview.Fields, Missing: preview.Missing, CaseVisible: preview.CaseVisible,
		LegalCaseID: q.LegalCaseID, ContactID: q.ContactID, RequestID: uuid.NewString(),
	}

	inertia.EncryptHistory(r)
	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

// Generate handles POST /erp/juridico/modelos/{id}/gerar.
func Generate(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.UseDocumentTemplates()); err != nil {
		return web.Fail(err)
	}
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	in, err := r.Validate[GenerateInput]()
	if err != nil {
		return web.Fail(err)
	}

	return runGenerate(r, id, in)
}

func runGenerate(r *web.Request, id int64, in GenerateInput) *web.Response {
	manual, err := parseManualValues(in.ValuesJSON)
	if err != nil {
		return web.Fail(err)
	}
	doc, err := svc.Generate(r, models.CurrentUser(r), tenancy.FirmID(r), id, svc.GenerateInput{
		RequestID: in.RequestID, LegalCaseID: in.LegalCaseID, ContactID: in.ContactID, ManualValues: manual,
	})
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect("/erp/juridico/documentos").
		With("status", fmt.Sprintf("Minuta criada no Cofre como rascunho (documento #%d).", doc.ID))
}

func parseManualValues(raw *string) (map[string]string, error) {
	if raw == nil || strings.TrimSpace(*raw) == "" {
		return map[string]string{}, nil
	}
	var out map[string]string
	if err := json.Unmarshal([]byte(strings.TrimSpace(*raw)), &out); err != nil {
		return nil, httperr.Field("valores", "Formato de valores inválido.")
	}

	return out, nil
}
