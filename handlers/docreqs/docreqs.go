// Package docreqs serves case-linked required client document checklists and validation endpoints.
package docreqs

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"io"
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
	"github.com/luisfelipeluis49/actaz/support/docvalidation"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// RequirementForm validates creating or updating a case document requirement.
type RequirementForm struct {
	Label        string `json:"label"`
	ExpectedKind string `json:"expected_kind"`
	MaxAgeDays   *int32 `json:"max_age_days"`
	ContactID    int64  `json:"contact_id"`
}

// Authorize checks documentos.validar before binding or DB access.
func (RequirementForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDocumentRequirements())
}

// Rules validates requirement fields.
func (f *RequirementForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Label, rule.Required.Message("Informe um nome com até 255 caracteres."), rule.Max(255).Message("Informe um nome com até 255 caracteres.")),
		rule.Field(&f.ExpectedKind, rule.Required.Message("Selecione um tipo de documento válido."), rule.In(models.ExpectedKinds...).Message("Selecione um tipo de documento válido.")),
		rule.Field(&f.ContactID, rule.Required.Message("Contato não encontrado no escritório.")),
	)
}

// AttachForm validates linking an existing Vault document to a requirement.
type AttachForm struct {
	VaultDocumentID int64 `json:"vault_document_id"`
}

// Authorize checks documentos.validar before validation.
func (AttachForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDocumentRequirements())
}

// Rules validates vault_document_id.
func (f *AttachForm) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.VaultDocumentID, rule.Required.Message("Selecione um documento do Cofre.")))
}

// DecisionForm validates staff confirmation (`validado` or `recusado`).
type DecisionForm struct {
	Status string  `json:"status"`
	Notes  *string `json:"notes"`
}

// Authorize checks documentos.validar before validation.
func (DecisionForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDocumentRequirements())
}

// Rules validates decision fields.
func (f *DecisionForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Status, rule.Required.Message("Decisão inválida: escolha 'validado' ou 'recusado'."), rule.In("validado", "recusado").Message("Decisão inválida: escolha 'validado' ou 'recusado'.")),
		rule.Field(&f.Notes, rule.Max(1000).Message("Use até 1000 caracteres.")),
	)
}

// UploadForm validates uploading a document directly to a requirement.
type UploadForm struct {
	Title *string     `json:"title"`
	File  *web.Upload `json:"file"`
}

// Authorize checks documentos.validar and law.vault.manage before body parsing.
func (UploadForm) Authorize(r *web.Request) error {
	if err := auth.Authorize(r, policies.ManageDocumentRequirements()); err != nil {
		return err
	}

	return auth.Authorize(r, policies.UploadVaultDocument())
}

// Rules validates upload file presence.
func (f *UploadForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Title, rule.Max(255).Message("Use até 255 caracteres.")),
		rule.Field(&f.File, rule.Required.Message("Anexe o arquivo do documento.")),
	)
}

// Store creates a required document checklist item on a visible legal case.
func Store(r *web.Request) *web.Response {
	form, err := r.Validate[RequirementForm]()
	if err != nil {
		return web.Fail(err)
	}
	legalCase, err := resolveVisibleCase(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := createRequirement(r, legalCase, form); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(caseShowPath(legalCase.ID))
}

func createRequirement(r *web.Request, legalCase *models.LegalCase, form RequirementForm) error {
	if err := validateRequirementExtra(form); err != nil {
		return err
	}
	firmID, userID := tenancy.FirmID(r), models.CurrentUser(r).ID
	if err := ensureFirmContact(r, firmID, form.ContactID); err != nil {
		return err
	}
	req, err := insertRequirement(r, firmID, legalCase.ID, userID, form)
	if err != nil {
		return err
	}

	return recordReqActivity(r, firmID, userID, "document_requirement.created", legalCase.ID, req.ID)
}

func insertRequirement(ctx context.Context, firmID, caseID, userID int64, form RequirementForm) (models.DocumentRequirement, error) {
	labelEnc, err := crypt.EncryptString(ctx, strings.TrimSpace(form.Label))
	if err != nil {
		return models.DocumentRequirement{}, err
	}
	req := models.DocumentRequirement{
		FirmID: firmID, LegalCaseID: caseID, ContactID: form.ContactID,
		LabelEncrypted: crypt.Encrypted[string]{Value: labelEnc}, ExpectedKind: strings.TrimSpace(form.ExpectedKind),
		MaxAgeDays: form.MaxAgeDays, Status: "pendente", CreatedByID: &userID,
	}

	return req, model.Create(ctx, &req)
}

// Update updates a case's required document metadata.
func Update(r *web.Request) *web.Response {
	form, err := r.Validate[RequirementForm]()
	if err != nil {
		return web.Fail(err)
	}
	legalCase, req, err := resolveCaseAndRequirement(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := updateRequirementRow(r, legalCase.FirmID, &req, form); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(caseShowPath(legalCase.ID))
}

func updateRequirementRow(ctx context.Context, firmID int64, req *models.DocumentRequirement, form RequirementForm) error {
	if err := validateRequirementExtra(form); err != nil {
		return err
	}
	if err := ensureFirmContact(ctx, firmID, form.ContactID); err != nil {
		return err
	}
	labelEnc, err := crypt.EncryptString(ctx, strings.TrimSpace(form.Label))
	if err != nil {
		return err
	}

	return model.Update(ctx, req, db.Values{
		"label_encrypted": labelEnc, "expected_kind": strings.TrimSpace(form.ExpectedKind),
		"max_age_days": form.MaxAgeDays, "contact_id": form.ContactID, "updated_at": date.Now(ctx).UTC(),
	})
}

// Destroy deletes a requirement and its append-only validation results under erasure GUC.
func Destroy(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageDocumentRequirements()); err != nil {
		return web.Fail(err)
	}
	legalCase, req, err := resolveCaseAndRequirement(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := deleteRequirementTree(r, legalCase.FirmID, req.ID); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(caseShowPath(legalCase.ID))
}

func deleteRequirementTree(ctx context.Context, firmID, reqID int64) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		if _, err := db.Exec(ctx, "SELECT set_config('actaz.erasure', 'on', true)"); err != nil {
			return err
		}
		if _, err := db.Exec(ctx, "DELETE FROM document_validation_results WHERE firm_id = ? AND requirement_id = ?", firmID, reqID); err != nil {
			return err
		}
		_, err := db.Exec(ctx, "DELETE FROM document_requirements WHERE firm_id = ? AND id = ?", firmID, reqID)

		return err
	})
}

// Upload stores a new Vault document linked to the case and runs validation.
func Upload(r *web.Request) *web.Response {
	form, err := r.Validate[UploadForm]()
	if err != nil {
		return web.Fail(err)
	}
	legalCase, req, err := resolveCaseAndRequirement(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := uploadAndValidate(r, legalCase, &req, form); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(caseShowPath(legalCase.ID))
}

func uploadAndValidate(r *web.Request, legalCase *models.LegalCase, req *models.DocumentRequirement, form UploadForm) error {
	data, err := readUploadBytes(form.File)
	if err != nil {
		return err
	}
	title := resolveUploadTitle(form.Title, req.LabelEncrypted.Value)
	user := models.CurrentUser(r)
	doc, err := vault.StoreBytes(r, legalCase.FirmID, vault.NewDocument{
		Title: title, Kind: "other", LegalCaseID: &legalCase.ID, ContactID: &req.ContactID,
		UploadedByID: &user.ID, RecordUpload: true,
	}, data)
	if err != nil {
		return err
	}

	return runValidation(r, user, req, &doc)
}

// Attach links an existing visible Vault document to the requirement and validates it.
func Attach(r *web.Request) *web.Response {
	form, err := r.Validate[AttachForm]()
	if err != nil {
		return web.Fail(err)
	}
	if err := auth.Authorize(r, policies.ViewVaultDocuments()); err != nil {
		return web.Fail(err)
	}
	legalCase, req, err := resolveCaseAndRequirement(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := attachAndValidate(r, legalCase, &req, form.VaultDocumentID); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(caseShowPath(legalCase.ID))
}

func attachAndValidate(r *web.Request, legalCase *models.LegalCase, req *models.DocumentRequirement, docID int64) error {
	doc, err := findAttachableVaultDoc(r, legalCase, docID)
	if err != nil {
		return err
	}

	return runValidation(r, models.CurrentUser(r), req, &doc)
}

// Revalidate triggers re-evaluation of the requirement's currently attached Vault document.
func Revalidate(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageDocumentRequirements()); err != nil {
		return web.Fail(err)
	}
	legalCase, req, err := resolveCaseAndRequirement(r)
	if err != nil {
		return web.Fail(err)
	}
	if req.VaultDocumentID == nil {
		return web.Fail(httperr.Field("vault_document_id", "Anexe ou envie um documento antes de validar."))
	}
	if err := attachAndValidate(r, legalCase, &req, *req.VaultDocumentID); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(caseShowPath(legalCase.ID))
}

// Decide records staff confirmation (`validado` or `recusado`) on a requirement.
func Decide(r *web.Request) *web.Response {
	form, err := r.Validate[DecisionForm]()
	if err != nil {
		return web.Fail(err)
	}
	legalCase, req, err := resolveCaseAndRequirement(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := auth.Authorize(r, policies.DecideDocumentRequirement(&req)); err != nil {
		return web.Fail(err)
	}
	if err := applyDecision(r, legalCase, &req, form); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(caseShowPath(legalCase.ID))
}

func applyDecision(r *web.Request, legalCase *models.LegalCase, req *models.DocumentRequirement, form DecisionForm) error {
	notesEnc, err := encryptOptionalNotes(r, form.Notes)
	if err != nil {
		return err
	}
	status := strings.TrimSpace(form.Status)
	userID, now := models.CurrentUser(r).ID, date.Now(r).UTC()
	if err := model.Update(r, req, db.Values{
		"status": status, "reviewed_by_id": userID, "reviewed_at": now, "review_notes_encrypted": notesEnc, "updated_at": now,
	}); err != nil {
		return err
	}

	return recordReqActivity(r, legalCase.FirmID, userID, decisionAction(status), legalCase.ID, req.ID)
}

func decisionAction(status string) string {
	if status == "validado" {
		return "document_requirement.validated"
	}

	return "document_requirement.rejected"
}

func resolveVisibleCase(r *web.Request) (*models.LegalCase, error) {
	caseID, err := r.PathInt("case_id")
	if err != nil {
		return nil, httperr.NotFound()
	}
	c, err := legalcase.FindVisible(r, caseID)
	if err != nil {
		return nil, err
	}
	if !tenancy.Can(r, policies.PermissionCasesView) {
		return nil, httperr.NotFound()
	}

	return c, nil
}

func resolveCaseAndRequirement(r *web.Request) (*models.LegalCase, models.DocumentRequirement, error) {
	legalCase, err := resolveVisibleCase(r)
	if err != nil {
		return nil, models.DocumentRequirement{}, err
	}
	id, err := r.PathInt("id")
	if err != nil {
		return nil, models.DocumentRequirement{}, httperr.NotFound()
	}
	req, err := model.Query[models.DocumentRequirement]().
		WhereEq("firm_id", legalCase.FirmID).WhereEq("legal_case_id", legalCase.ID).WhereEq("id", id).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, models.DocumentRequirement{}, httperr.NotFound()
	}

	return legalCase, req, err
}

func findAttachableVaultDoc(r *web.Request, legalCase *models.LegalCase, docID int64) (models.VaultDocument, error) {
	doc, err := model.Query[models.VaultDocument]().
		WhereEq("firm_id", legalCase.FirmID).WhereEq("id", docID).WhereNull("deleted_at").WhereNull("erased_at").First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return models.VaultDocument{}, httperr.NotFound()
	}
	if err != nil {
		return models.VaultDocument{}, err
	}
	visible, err := vault.IsVisibleTo(r, &doc)
	if err != nil || !visible || (doc.LegalCaseID != nil && *doc.LegalCaseID != legalCase.ID) {
		return models.VaultDocument{}, httperr.NotFound()
	}

	return doc, nil
}

func runValidation(r *web.Request, user *models.User, req *models.DocumentRequirement, doc *models.VaultDocument) error {
	geminiOn := services.From(r).Settings.Gemini.IsConfigured()
	_, err := docvalidation.Validate(r, geminiOn, user, req, doc)

	return err
}

func validateRequirementExtra(form RequirementForm) error {
	if strings.TrimSpace(form.Label) == "" {
		return httperr.Field("label", "Informe um nome com até 255 caracteres.")
	}
	if form.MaxAgeDays != nil && *form.MaxAgeDays <= 0 {
		return httperr.Field("max_age_days", "A idade máxima em dias deve ser maior que zero.")
	}

	return nil
}

func ensureFirmContact(ctx context.Context, firmID, contactID int64) error {
	_, err := model.Query[models.Contact]().WhereEq("firm_id", firmID).WhereEq("id", contactID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.Field("contact_id", "Contato não encontrado no escritório.")
	}

	return err
}

func readUploadBytes(file *web.Upload) ([]byte, error) {
	if file.Size > vault.MaxDocumentBytes {
		return nil, httperr.Field("file", "O documento deve ter até 10 MB.")
	}
	opened, err := file.Open()
	if err != nil {
		return nil, err
	}
	defer func() { _ = opened.Close() }()
	data, err := io.ReadAll(io.LimitReader(opened, vault.MaxDocumentBytes+1))
	if err != nil {
		return nil, err
	}
	if len(data) == 0 || len(data) > vault.MaxDocumentBytes {
		return nil, httperr.Field("file", "O documento deve ter até 10 MB.")
	}

	return data, nil
}

func resolveUploadTitle(raw *string, fallback string) string {
	if raw == nil {
		return fallback
	}
	trimmed := strings.TrimSpace(*raw)
	if trimmed == "" {
		return fallback
	}

	return trimmed
}

func encryptOptionalNotes(ctx context.Context, raw *string) (*crypt.Encrypted[string], error) {
	if raw == nil {
		return nil, nil
	}
	trimmed := strings.TrimSpace(*raw)
	if trimmed == "" {
		return nil, nil
	}
	enc, err := crypt.EncryptString(ctx, trimmed)
	if err != nil {
		return nil, err
	}

	return &crypt.Encrypted[string]{Value: enc}, nil
}

func recordReqActivity(ctx context.Context, firmID, userID int64, action string, caseID, reqID int64) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &userID, Action: action,
		SubjectType: "legal_case", SubjectID: &caseID, Metadata: map[string]any{"requirement_id": reqID},
	})

	return err
}

func caseShowPath(caseID int64) string {
	return fmt.Sprintf("/erp/juridico/processos/%d", caseID)
}
