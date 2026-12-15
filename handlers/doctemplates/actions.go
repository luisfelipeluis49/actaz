package doctemplates

import (
	"fmt"

	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/doctemplates"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// StoreClause handles POST /erp/juridico/modelos/clausulas.
func StoreClause(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageDocumentTemplates()); err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[ClauseForm]()
	if err != nil {
		return web.Fail(err)
	}
	ci := toClauseInput(in.Category, in.Title, in.Tags, in.AppliesTo, in.Body, in.ChangeNote)
	if _, err := svc.CreateClause(r, tenancy.FirmID(r), models.CurrentUser(r).ID, ci); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Cláusula criada.")
}

// StoreClauseVersion handles POST /erp/juridico/modelos/clausulas/{id}/versoes.
func StoreClauseVersion(r *web.Request) *web.Response {
	id, firmID, err := authorizeAndFindClauseID(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[ClauseVersionForm]()
	if err != nil {
		return web.Fail(err)
	}
	ci := toClauseInput(in.Category, in.Title, in.Tags, in.AppliesTo, in.Body, in.ChangeNote)
	if _, err := svc.NewClauseVersion(r, firmID, models.CurrentUser(r).ID, id, in.ExpectedRevision, ci); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Nova versão da cláusula salva.")
}

// SetClauseActive handles POST /erp/juridico/modelos/clausulas/{id}/ativo.
func SetClauseActive(r *web.Request) *web.Response {
	id, firmID, err := authorizeAndFindClauseID(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[ClauseActiveForm]()
	if err != nil {
		return web.Fail(err)
	}
	if err := svc.SetClauseActive(r, firmID, models.CurrentUser(r).ID, id, in.ExpectedRevision, in.Active); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Cláusula atualizada.")
}

// StoreTemplate handles POST /erp/juridico/modelos.
func StoreTemplate(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageDocumentTemplates()); err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[TemplateForm]()
	if err != nil {
		return web.Fail(err)
	}
	ti := svc.TemplateInput{
		Name: in.Name, DocumentType: in.DocumentType, Restricted: boolOrFalse(in.Restricted),
		Source: in.Source, ChangeNote: trimNonEmpty(in.ChangeNote),
	}
	if _, err := svc.CreateTemplate(r, tenancy.FirmID(r), models.CurrentUser(r).ID, ti); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Modelo criado. Publique uma versão para gerar documentos.")
}

// StoreTemplateVersion handles POST /erp/juridico/modelos/{id}/versoes.
func StoreTemplateVersion(r *web.Request) *web.Response {
	id, firmID, err := authorizeAndFindTemplateID(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[TemplateVersionForm]()
	if err != nil {
		return web.Fail(err)
	}
	ti := svc.TemplateInput{
		Name: in.Name, DocumentType: in.DocumentType, Restricted: boolOrFalse(in.Restricted),
		Source: in.Source, ChangeNote: trimNonEmpty(in.ChangeNote),
	}
	if _, err := svc.NewTemplateVersion(r, firmID, models.CurrentUser(r).ID, id, in.ExpectedRevision, ti); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Nova versão do modelo salva (não publicada).")
}

// Publish handles POST /erp/juridico/modelos/{id}/publicar.
func Publish(r *web.Request) *web.Response {
	id, firmID, err := authorizeAndFindTemplateID(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[PublishForm]()
	if err != nil {
		return web.Fail(err)
	}
	if err := svc.Publish(r, firmID, models.CurrentUser(r).ID, id, in.ExpectedRevision, in.VersionID); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Versão publicada.")
}

// Unpublish handles POST /erp/juridico/modelos/{id}/despublicar.
func Unpublish(r *web.Request) *web.Response {
	id, firmID, err := authorizeAndFindTemplateID(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[RevisionForm]()
	if err != nil {
		return web.Fail(err)
	}
	if err := svc.Unpublish(r, firmID, models.CurrentUser(r).ID, id, in.ExpectedRevision); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Modelo despublicado. O histórico foi mantido.")
}

// LoadStarter handles POST /erp/juridico/modelos/carregar-iniciais.
func LoadStarter(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageDocumentTemplates()); err != nil {
		return web.Fail(err)
	}
	report, err := svc.Load(r, tenancy.FirmID(r), models.CurrentUser(r).ID)
	if err != nil {
		return web.Fail(err)
	}
	msg := fmt.Sprintf("Modelos iniciais carregados: %d cláusulas e %d modelos. Revise antes do uso.",
		report.ClausesCreated, report.TemplatesCreated)

	return web.Redirect(indexPath).With("status", msg)
}

func authorizeAndFindClauseID(r *web.Request) (int64, int64, error) {
	if err := auth.Authorize(r, policies.ManageDocumentTemplates()); err != nil {
		return 0, 0, err
	}
	id, err := r.PathInt("id")
	if err != nil {
		return 0, 0, httperr.NotFound()
	}
	firmID := tenancy.FirmID(r)
	_, err = svc.FindClause(r, firmID, id)

	return id, firmID, err
}

func authorizeAndFindTemplateID(r *web.Request) (int64, int64, error) {
	if err := auth.Authorize(r, policies.ManageDocumentTemplates()); err != nil {
		return 0, 0, err
	}
	id, err := r.PathInt("id")
	if err != nil {
		return 0, 0, httperr.NotFound()
	}
	firmID := tenancy.FirmID(r)
	_, err = svc.FindTemplate(r, firmID, id)

	return id, firmID, err
}

func boolOrFalse(v *bool) bool {
	return v != nil && *v
}
