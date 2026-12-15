package portal

import (
	"database/sql"
	"errors"
	"fmt"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/portal"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// CasePortalInput validates PUT /erp/juridico/cases/{id}/portal.
type CasePortalInput struct {
	PortalEnabled       bool    `json:"portal_enabled"`
	PortalStatusSummary *string `json:"portal_status_summary"`
}

// Authorize checks portal management access.
func (CasePortalInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManagePortal())
}

// Rules validates case portal settings.
func (i *CasePortalInput) Rules() validation.Rules {
	return validation.For(i, rule.Field(&i.PortalStatusSummary, rule.Max(1000).Message("Use até 1000 caracteres.")))
}

// PublicationPortalInput validates PUT /erp/juridico/cases/{case_id}/publicacoes/{pub_id}/portal.
type PublicationPortalInput struct {
	PortalVisible bool    `json:"portal_visible"`
	PortalSummary *string `json:"portal_summary"`
}

// Authorize checks portal management access.
func (PublicationPortalInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManagePortal())
}

// Rules validates publication portal visibility.
func (i *PublicationPortalInput) Rules() validation.Rules {
	return validation.For(i, rule.Field(&i.PortalSummary, rule.Max(2000).Message("Use até 2000 caracteres.")))
}

// DeadlinePortalInput validates PUT /erp/juridico/cases/{case_id}/prazos/{deadline_id}/portal.
type DeadlinePortalInput struct {
	PortalVisible bool `json:"portal_visible"`
}

// Authorize checks portal management access.
func (DeadlinePortalInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManagePortal())
}

// Rules returns empty rules.
func (i *DeadlinePortalInput) Rules() validation.Rules { return validation.For(i) }

// RequirementPortalInput validates PUT /erp/juridico/processos/{case_id}/documentos-exigidos/{id}/portal.
type RequirementPortalInput struct {
	PortalRequested     bool       `json:"portal_requested"`
	PortalInstruction   *string    `json:"portal_instruction"`
	PortalDueOn         *date.Date `json:"portal_due_on"`
	PortalClientMessage *string    `json:"portal_client_message"`
}

// Authorize checks portal management access.
func (RequirementPortalInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManagePortal())
}

// Rules validates requirement portal settings.
func (i *RequirementPortalInput) Rules() validation.Rules {
	return validation.For(i,
		rule.Field(&i.PortalInstruction, rule.Max(1000).Message("Use até 1000 caracteres.")),
		rule.Field(&i.PortalClientMessage, rule.Max(1000).Message("Use até 1000 caracteres.")),
	)
}

// UpdateCasePortal handles PUT /erp/juridico/cases/{id}/portal.
func UpdateCasePortal(r *web.Request) *web.Response {
	lc, err := authorizePortalCase(r, "id")
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[CasePortalInput]()
	if err != nil {
		return web.Fail(err)
	}
	if in.PortalEnabled && lc.IsSealed {
		return web.Fail(httperr.Field("portal_enabled", "Processos em segredo de justiça não podem ser exibidos no portal."))
	}
	if err := saveCasePortal(r, lc, in); err != nil {
		return web.Fail(err)
	}
	return web.Redirect(fmt.Sprintf("/erp/juridico/cases/%d", lc.ID)).With("status", "Configuração do portal atualizada.")
}

func saveCasePortal(r *web.Request, lc *models.LegalCase, in CasePortalInput) error {
	return model.Update(r, lc, db.Values{
		"portal_enabled": in.PortalEnabled, "portal_status_summary_encrypted": encryptedOpt(in.PortalStatusSummary),
	})
}

// UpdatePublicationPortal handles PUT /erp/juridico/cases/{case_id}/publicacoes/{pub_id}/portal.
func UpdatePublicationPortal(r *web.Request) *web.Response {
	lc, err := authorizePortalCase(r, "case_id")
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[PublicationPortalInput]()
	if err != nil {
		return web.Fail(err)
	}
	if err := savePublicationPortal(r, lc, in); err != nil {
		return web.Fail(err)
	}
	return web.Redirect(fmt.Sprintf("/erp/juridico/cases/%d", lc.ID)).With("status", "Visibilidade do andamento atualizada.")
}

func savePublicationPortal(r *web.Request, lc *models.LegalCase, in PublicationPortalInput) error {
	if in.PortalVisible && lc.IsSealed {
		return httperr.Field("portal_visible", "Processos em segredo de justiça não podem exibir andamentos no portal.")
	}
	pub, err := findCasePublication(r, lc.FirmID, lc.ID)
	if err != nil {
		return err
	}
	enc := encryptedOpt(in.PortalSummary)
	if in.PortalVisible && enc == nil {
		return httperr.Field("portal_summary", "Informe um resumo em linguagem clara antes de exibir ao cliente.")
	}
	return applyPublicationPortal(r, &pub, in.PortalVisible, enc)
}

func applyPublicationPortal(r *web.Request, pub *models.Publication, visible bool, enc *crypt.Encrypted[string]) error {
	var approvedBy *int64
	var approvedAt any
	if enc != nil {
		uid := models.CurrentUser(r).ID
		approvedBy, approvedAt = &uid, date.Now(r)
	}
	return model.Update(r, pub, db.Values{
		"portal_visible": visible, "portal_summary_encrypted": enc,
		"portal_summary_approved_by_id": approvedBy, "portal_summary_approved_at": approvedAt,
	})
}

// UpdateDeadlinePortal handles PUT /erp/juridico/cases/{case_id}/prazos/{deadline_id}/portal.
func UpdateDeadlinePortal(r *web.Request) *web.Response {
	lc, err := authorizePortalCase(r, "case_id")
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[DeadlinePortalInput]()
	if err != nil {
		return web.Fail(err)
	}
	if err := saveDeadlinePortal(r, lc, in.PortalVisible); err != nil {
		return web.Fail(err)
	}
	return web.Redirect(fmt.Sprintf("/erp/juridico/cases/%d", lc.ID)).With("status", "Visibilidade do prazo atualizada.")
}

func saveDeadlinePortal(r *web.Request, lc *models.LegalCase, visible bool) error {
	if visible && lc.IsSealed {
		return httperr.Field("portal_visible", "Processos em segredo de justiça não podem exibir prazos no portal.")
	}
	dlID, err := r.PathInt("deadline_id")
	if err != nil {
		return err
	}
	return updateDeadlineVisibility(r, lc.FirmID, lc.ID, dlID, visible)
}

func authorizePortalCase(r *web.Request, param string) (*models.LegalCase, error) {
	if err := auth.Authorize(r, policies.ManagePortal()); err != nil {
		return nil, err
	}
	return authorizeCaseUpdate(r, param)
}

func updateDeadlineVisibility(r *web.Request, firmID, caseID, dlID int64, visible bool) error {
	res, err := db.Exec(r, `UPDATE deadlines SET portal_visible = ?, updated_at = ?
WHERE firm_id = ? AND legal_case_id = ? AND id = ?`, visible, date.Now(r), firmID, caseID, dlID)
	if err != nil {
		return err
	}
	affected, err := res.RowsAffected()
	if err != nil {
		return err
	}
	if affected == 0 {
		return httperr.NotFound()
	}
	return nil
}

// UpdateRequirementPortal handles PUT /erp/juridico/processos/{case_id}/documentos-exigidos/{id}/portal.
func UpdateRequirementPortal(r *web.Request) *web.Response {
	lc, err := authorizePortalCase(r, "case_id")
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[RequirementPortalInput]()
	if err != nil {
		return web.Fail(err)
	}
	if err := saveRequirementPortal(r, lc, in); err != nil {
		return web.Fail(err)
	}
	return web.Redirect(fmt.Sprintf("/erp/juridico/cases/%d", lc.ID)).With("status", "Solicitação no Portal do Cliente atualizada.")
}

func saveRequirementPortal(r *web.Request, lc *models.LegalCase, in RequirementPortalInput) error {
	if in.PortalRequested && lc.IsSealed {
		return httperr.Field("portal_requested", "Processos em segredo de justiça não podem solicitar documentos pelo portal.")
	}
	req, err := findCaseRequirement(r, lc.FirmID, lc.ID)
	if err != nil {
		return err
	}
	was := req.PortalRequested
	if err := updateReqFields(r, &req, in); err != nil {
		return err
	}
	if in.PortalRequested && !was {
		return notifyReqIfContact(r, lc.FirmID, lc.ID, &req)
	}
	return nil
}

func updateReqFields(r *web.Request, req *models.DocumentRequirement, in RequirementPortalInput) error {
	instr, err := encryptTrimmedOpt(r, in.PortalInstruction)
	if err != nil {
		return err
	}
	msg, err := encryptTrimmedOpt(r, in.PortalClientMessage)
	if err != nil {
		return err
	}
	return model.Update(r, req, db.Values{
		"portal_requested": in.PortalRequested, "portal_instruction_encrypted": instr,
		"portal_due_on": in.PortalDueOn, "portal_client_message_encrypted": msg,
	})
}

func notifyReqIfContact(r *web.Request, firmID, caseID int64, req *models.DocumentRequirement) error {
	c, err := model.Query[models.Contact]().WhereEq("firm_id", firmID).WhereEq("id", req.ContactID).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return nil
	}
	if err != nil {
		return err
	}
	url := fmt.Sprintf("%s/portal/processos/%d", requestOrigin(r), caseID)
	return portal.NotifyDocumentRequest(r, *tenancy.CurrentFirm(r), c, req, url, services.From(r).PortalMailer)
}

func authorizeCaseUpdate(r *web.Request, param string) (*models.LegalCase, error) {
	id, err := r.PathInt(param)
	if err != nil {
		return nil, err
	}
	lc, err := legalcase.FindVisible(r, id)
	if err != nil {
		return nil, err
	}
	return lc, auth.Authorize(r, policies.UpdateCase(lc))
}

func findCasePublication(r *web.Request, firmID, caseID int64) (models.Publication, error) {
	pubID, err := r.PathInt("pub_id")
	if err != nil {
		return models.Publication{}, err
	}
	pub, err := model.Query[models.Publication]().WhereEq("firm_id", firmID).
		WhereEq("legal_case_id", caseID).WhereEq("id", pubID).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return models.Publication{}, httperr.NotFound()
	}
	return pub, err
}

func findCaseRequirement(r *web.Request, firmID, caseID int64) (models.DocumentRequirement, error) {
	reqID, err := r.PathInt("id")
	if err != nil {
		return models.DocumentRequirement{}, err
	}
	req, err := model.Query[models.DocumentRequirement]().WhereEq("firm_id", firmID).
		WhereEq("legal_case_id", caseID).WhereEq("id", reqID).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return models.DocumentRequirement{}, httperr.NotFound()
	}
	return req, err
}

func encryptedOpt(raw *string) *crypt.Encrypted[string] {
	if raw == nil {
		return nil
	}
	trimmed := strings.TrimSpace(*raw)
	if trimmed == "" {
		return nil
	}
	enc := crypt.NewEncrypted(trimmed)
	return &enc
}

func encryptTrimmedOpt(r *web.Request, raw *string) (*string, error) {
	if raw == nil {
		return nil, nil
	}
	trimmed := strings.TrimSpace(*raw)
	if trimmed == "" {
		return nil, nil
	}
	enc, err := crypt.EncryptString(r, trimmed)
	return &enc, err
}
