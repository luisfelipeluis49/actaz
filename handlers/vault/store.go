package vault

import (
	"context"
	"database/sql"
	"errors"
	"io"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	svc "github.com/luisfelipeluis49/actaz/support/vault"
)

// StoreDocumentForm holds validated inputs for uploading a Vault document.
type StoreDocumentForm struct {
	Title                    string      `json:"title"`
	Kind                     string      `json:"kind"`
	LegalCaseID              *int64      `json:"legal_case_id"`
	ContactID                *int64      `json:"contact_id"`
	LifecycleState           string      `json:"lifecycle_state"`
	RequiresReview           bool        `json:"requires_review"`
	DocumentOrigin           string      `json:"document_origin"`
	DigitizedAt              *date.Date  `json:"digitized_at"`
	DigitizedByName          string      `json:"digitized_by_name"`
	DigitizationDocumentType string      `json:"digitization_document_type"`
	DigitizationProcess      string      `json:"digitization_process"`
	File                     *web.Upload `json:"file"`
}

// Authorize checks upload permission before validation or body access.
func (StoreDocumentForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.UploadVaultDocument())
}

// Rules validates required Vault upload fields with pt-BR messages.
func (f *StoreDocumentForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Title, rule.Required.Message("Informe um título para o documento."), rule.Max(255).Message("Use até 255 caracteres.")),
		rule.Field(&f.Kind, rule.Required.Message("Selecione um tipo de documento."), rule.In(models.DocumentKinds...).Message("Selecione um tipo de documento válido.")),
		rule.Field(&f.DigitizedByName, rule.Max(255).Message("Use até 255 caracteres.")),
		rule.Field(&f.DigitizationDocumentType, rule.Max(120).Message("Use até 120 caracteres.")),
		rule.Field(&f.DigitizationProcess, rule.Max(1000).Message("Use até 1000 caracteres.")),
		rule.Field(&f.File, rule.Required.Message("Anexe o arquivo do documento.")),
	)
}

// Store encrypts and saves a new Vault document.
func Store(r *web.Request) *web.Response {
	form, err := r.Validate[StoreDocumentForm]()
	if err != nil {
		return web.Fail(err)
	}
	if err := saveUploadedDocument(r, form); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Documento salvo no Cofre.")
}

func saveUploadedDocument(r *web.Request, form StoreDocumentForm) error {
	legalCase, err := resolveUploadLinks(r, form)
	if err != nil {
		return err
	}
	state, origin, err := resolveUploadMetadata(form)
	if err != nil {
		return err
	}
	data, err := readUploadBytes(form.File)
	if err != nil {
		return err
	}

	return persistUpload(r, form, legalCase, state, origin, data)
}

func resolveUploadLinks(r *web.Request, form StoreDocumentForm) (*models.LegalCase, error) {
	legalCase, err := findCaseLink(r, form.LegalCaseID)
	if err != nil {
		return nil, err
	}
	if form.ContactID != nil {
		if err := validateContactLink(r, *form.ContactID, legalCase); err != nil {
			return nil, err
		}
	}

	return legalCase, nil
}

func findCaseLink(r *web.Request, caseID *int64) (*models.LegalCase, error) {
	if caseID == nil {
		return nil, nil
	}
	if !tenancy.Can(r, policies.PermissionCasesView) {
		return nil, httperr.NotFound()
	}

	return legalcase.FindVisible(r, *caseID)
}

func validateContactLink(r *web.Request, contactID int64, legalCase *models.LegalCase) error {
	if err := auth.Authorize(r, policies.ViewContacts()); err != nil {
		return err
	}
	contact, err := model.Query[models.Contact]().Scope(tenancy.InCurrentFirm[models.Contact](r)).WhereEq("id", contactID).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.NotFound()
	}
	if err != nil {
		return err
	}
	if legalCase != nil && legalCase.ContactID != nil && *legalCase.ContactID != contactID {
		return httperr.Field("contact_id", "O contato selecionado não pertence ao processo.")
	}
	_ = contact

	return nil
}

func resolveUploadMetadata(form StoreDocumentForm) (string, string, error) {
	state := strings.TrimSpace(form.LifecycleState)
	if state == "" {
		state = models.StateArquivado
	}
	if state != models.StateSolicitado && state != models.StateRascunho && state != models.StateArquivado {
		return "", "", httperr.Field("lifecycle_state", "Estado inicial inválido.")
	}
	if form.RequiresReview && state == models.StateArquivado {
		return "", "", httperr.Field("lifecycle_state", "Documentos que exigem revisão devem iniciar em 'solicitado' ou 'rascunho'.")
	}
	origin, err := resolveOriginMetadata(form)

	return state, origin, err
}

func resolveOriginMetadata(form StoreDocumentForm) (string, error) {
	origin := strings.TrimSpace(form.DocumentOrigin)
	if origin == "" {
		origin = models.OriginNatoDigital
	}
	if origin != models.OriginNatoDigital && origin != models.OriginDigitalizado {
		return "", httperr.Field("document_origin", "Origem do documento inválida.")
	}
	if origin == models.OriginDigitalizado {
		return origin, validateDigitizedFields(form)
	}

	return origin, nil
}

func validateDigitizedFields(form StoreDocumentForm) error {
	switch {
	case form.DigitizedAt == nil:
		return httperr.Field("digitized_at", "Informe a data da digitalização (Decreto 10.278/2020).")
	case strings.TrimSpace(form.DigitizedByName) == "":
		return httperr.Field("digitized_by_name", "Informe o responsável pela digitalização (Decreto 10.278/2020).")
	case strings.TrimSpace(form.DigitizationDocumentType) == "":
		return httperr.Field("digitization_document_type", "Informe o tipo documental (Decreto 10.278/2020).")
	case strings.TrimSpace(form.DigitizationProcess) == "":
		return httperr.Field("digitization_process", "Informe a descrição do processo de digitalização (Decreto 10.278/2020).")
	default:
		return nil
	}
}

func readUploadBytes(file *web.Upload) ([]byte, error) {
	if file.Size > svc.MaxDocumentBytes {
		return nil, httperr.Field("file", "O documento deve ter até 10 MB.")
	}
	opened, err := file.Open()
	if err != nil {
		return nil, err
	}
	defer func() { _ = opened.Close() }()
	data, err := io.ReadAll(io.LimitReader(opened, svc.MaxDocumentBytes+1))
	if err != nil {
		return nil, err
	}
	if len(data) == 0 || len(data) > svc.MaxDocumentBytes {
		return nil, httperr.Field("file", "O documento deve ter até 10 MB.")
	}

	return data, nil
}

func persistUpload(r *web.Request, form StoreDocumentForm, legalCase *models.LegalCase, state, origin string, data []byte) error {
	firmID, userID := tenancy.FirmID(r), models.CurrentUser(r).ID
	defaultLevel, _, err := svc.SecurityDefaults(r, firmID)
	if err != nil {
		return err
	}
	prep, err := prepareUploadObject(r, firmID, form.Title, data)
	if err != nil {
		return err
	}
	if err := commitUploadTransaction(r, prep, form, legalCase, firmID, userID, defaultLevel, state, origin); err != nil {
		_ = svc.DiscardObject(r, prep.StoragePath)
		return err
	}

	return nil
}

func prepareUploadObject(ctx context.Context, firmID int64, title string, data []byte) (svc.PreparedDocument, error) {
	id, err := svc.ReserveDocumentID(ctx)
	if err != nil {
		return svc.PreparedDocument{}, err
	}

	return svc.PrepareDocument(ctx, firmID, id, title, data)
}

func commitUploadTransaction(r *web.Request, prep svc.PreparedDocument, form StoreDocumentForm, legalCase *models.LegalCase, firmID, userID int64, defaultLevel, state, origin string) error {
	in := newDocInput(form, legalCase, userID)

	return db.Transaction(r, func(ctx context.Context) error {
		docID, err := svc.InsertPrepared(ctx, prep, in, nil)
		if err != nil {
			return err
		}

		return finalizeStoredUpload(ctx, form, docID, legalCase, firmID, userID, defaultLevel, state, origin)
	})
}

func newDocInput(form StoreDocumentForm, legalCase *models.LegalCase, userID int64) svc.NewDocument {
	var caseID *int64
	if legalCase != nil {
		caseID = &legalCase.ID
	}

	return svc.NewDocument{
		Title: form.Title, Kind: form.Kind, LegalCaseID: caseID, ContactID: form.ContactID,
		UploadedByID: &userID, RecordUpload: true,
	}
}

func finalizeStoredUpload(ctx context.Context, form StoreDocumentForm, docID int64, legalCase *models.LegalCase, firmID, userID int64, defaultLevel, state, origin string) error {
	if err := applyUploadDefaults(ctx, firmID, docID, userID, defaultLevel, state, form.RequiresReview); err != nil {
		return err
	}
	if origin == models.OriginDigitalizado {
		if err := svc.SaveDigitizationMetadata(ctx, firmID, docID, digitizationOf(form, origin)); err != nil {
			return err
		}
	}
	if err := recomputeClosedCaseRetention(ctx, firmID, legalCase, state); err != nil {
		return err
	}
	if legalCase != nil {
		return legalcase.RecordView(ctx, legalCase, userID, models.SurfaceVault)
	}

	return nil
}

func applyUploadDefaults(ctx context.Context, firmID, docID, userID int64, defaultLevel, state string, requiresReview bool) error {
	if defaultLevel != models.LevelNormal {
		if _, err := db.Exec(ctx, "UPDATE vault_documents SET confidentiality_level = ? WHERE firm_id = ? AND id = ?", defaultLevel, firmID, docID); err != nil {
			return err
		}
	}
	if state == models.StateArquivado && !requiresReview {
		return nil
	}
	var authorID *int64
	if state == models.StateRascunho {
		authorID = &userID
	}
	_, err := db.Exec(ctx, "UPDATE vault_documents SET lifecycle_state = ?, requires_review = ?, draft_author_id = ? WHERE firm_id = ? AND id = ?",
		state, requiresReview, authorID, firmID, docID)

	return err
}

func digitizationOf(form StoreDocumentForm, origin string) svc.DigitizationInput {
	return svc.DigitizationInput{
		Origin: origin, DigitizedAt: form.DigitizedAt, ByName: form.DigitizedByName,
		DocumentType: form.DigitizationDocumentType, Process: form.DigitizationProcess,
	}
}

func recomputeClosedCaseRetention(ctx context.Context, firmID int64, c *models.LegalCase, state string) error {
	if state != models.StateArquivado || c == nil || c.ClosedOn == nil || (c.Status != "closed" && c.Status != "archived") {
		return nil
	}

	return svc.RecomputeCaseRetention(ctx, firmID, c.ID, c.Status, c.ClosedOn)
}
