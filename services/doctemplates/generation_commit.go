package doctemplates

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"net/http"
	"strings"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// Generate renders a published template to a Vault draft PDF, idempotently by RequestID.
func Generate(ctx context.Context, user *models.User, firmID, templateID int64, in GenerateInput) (models.VaultDocument, error) {
	if !ValidRequestID(in.RequestID) {
		return models.VaultDocument{}, httperr.Field("request_id", "Identificador de geração inválido.")
	}
	if existing, ok, err := replayGeneration(ctx, user, firmID, in.RequestID); err != nil || ok {
		return existing, err
	}
	loaded, values, err := prepareGenerationInputs(ctx, user, firmID, templateID, in)
	if err != nil {
		return models.VaultDocument{}, err
	}

	return commitGeneratedDraft(ctx, user, firmID, in.RequestID, loaded, values)
}

func prepareGenerationInputs(ctx context.Context, user *models.User, firmID, templateID int64, in GenerateInput) (loadedTemplate, Values, error) {
	loaded, err := loadPublishedTemplate(ctx, user, firmID, templateID, in.LegalCaseID, in.ContactID)
	if err != nil {
		return loadedTemplate{}, nil, err
	}
	values, err := mergeManualValues(loaded, in.ManualValues)
	if err != nil {
		return loadedTemplate{}, nil, err
	}
	if err := ensureNoMissingFields(loaded, values); err != nil {
		return loadedTemplate{}, nil, err
	}

	return loaded, values, nil
}

func mergeManualValues(loaded loadedTemplate, manual map[string]string) (Values, error) {
	values := make(Values, len(loaded.resolved.Values)+len(manual))
	for k, v := range loaded.resolved.Values {
		values[k] = v
	}
	for field, raw := range manual {
		if err := addManualValue(loaded, field, raw, values); err != nil {
			return nil, err
		}
	}

	return values, nil
}

func addManualValue(loaded loadedTemplate, field, raw string, values Values) error {
	if _, used := loaded.usedFields[field]; !IsKnownField(field) || !used {
		return httperr.Field("valores", "Campo não utilizado neste modelo.")
	}
	if _, already := loaded.resolved.Values[field]; already {
		return httperr.Field("valores", "Campo já preenchido a partir dos dados do escritório.")
	}
	cleaned, err := SanitizeValue(raw)
	if err != nil {
		return httperr.Field("valores", err.Error())
	}
	if cleaned != "" {
		values[field] = cleaned
	}

	return nil
}

func ensureNoMissingFields(loaded loadedTemplate, values Values) error {
	missing := findMissingFields(loaded, values)
	if len(missing) == 0 {
		return nil
	}
	labels := make([]string, 0, len(missing))
	for _, spec := range Fields {
		if _, ok := missing[spec.Name]; ok {
			labels = append(labels, spec.Label)
		}
	}

	return httperr.Field("valores", "Preencha os campos antes de gerar: "+strings.Join(labels, ", ")+".")
}

func commitGeneratedDraft(ctx context.Context, user *models.User, firmID int64, requestID string, loaded loadedTemplate, values Values) (models.VaultDocument, error) {
	prep, valuesEnc, clauseIDsJSON, level, err := stageGeneratedDraft(ctx, firmID, loaded, values)
	if err != nil {
		return models.VaultDocument{}, err
	}
	vaultID, err := persistGeneratedDraftTx(ctx, user.ID, firmID, requestID, loaded, prep, valuesEnc, clauseIDsJSON, level)
	if err != nil {
		_ = vault.DiscardObject(ctx, prep.StoragePath)
		return models.VaultDocument{}, err
	}
	if vaultID == 0 {
		return handleGenerationRace(ctx, user, firmID, requestID, prep.StoragePath)
	}

	return finalizeGeneratedDraft(ctx, user, firmID, vaultID, loaded)
}

func stageGeneratedDraft(ctx context.Context, firmID int64, loaded loadedTemplate, values Values) (vault.PreparedDocument, string, string, string, error) {
	text, err := Render(loaded.nodes, values, loaded.clauses)
	if err != nil {
		return vault.PreparedDocument{}, "", "", "", httperr.Field("source", err.Error())
	}
	title := documentTitle(loaded.template.Name)
	pdfBytes := RenderPDF(LayoutPDFLines(title, text))
	level, err := resolveDraftLevel(ctx, firmID, loaded.resolved.Case)
	if err != nil {
		return vault.PreparedDocument{}, "", "", "", err
	}
	valuesEnc, clauseIDsJSON, err := encodeGenerationMeta(ctx, values, loaded.clauseVersionIDs)
	if err != nil {
		return vault.PreparedDocument{}, "", "", "", err
	}
	prep, err := prepareDraftObject(ctx, firmID, title, pdfBytes)

	return prep, valuesEnc, clauseIDsJSON, level, err
}

func resolveDraftLevel(ctx context.Context, firmID int64, c *models.LegalCase) (string, error) {
	firmDefault, _, err := vault.SecurityDefaults(ctx, firmID)
	if err != nil {
		return "", err
	}
	var caseLevel *string
	if c != nil {
		lvl := c.EffectiveConfidentiality()
		caseLevel = &lvl
	}

	return InheritedLevel(caseLevel, firmDefault), nil
}

func encodeGenerationMeta(ctx context.Context, values Values, clauseVersionIDs []int64) (string, string, error) {
	valuesJSON, err := json.Marshal(values)
	if err != nil {
		return "", "", err
	}
	valuesEnc, err := crypt.EncryptString(ctx, string(valuesJSON))
	if err != nil {
		return "", "", err
	}
	clauseIDsJSON, err := json.Marshal(clauseVersionIDs)

	return valuesEnc, string(clauseIDsJSON), err
}

func prepareDraftObject(ctx context.Context, firmID int64, title string, pdfBytes []byte) (vault.PreparedDocument, error) {
	docID, err := vault.ReserveDocumentID(ctx)
	if err != nil {
		return vault.PreparedDocument{}, err
	}

	return vault.PrepareDocument(ctx, firmID, docID, title, pdfBytes)
}

func persistGeneratedDraftTx(ctx context.Context, actorID, firmID int64, requestID string, loaded loadedTemplate, prep vault.PreparedDocument, valuesEnc, clauseIDsJSON, level string) (int64, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		genID, err := claimGenerationRow(ctx, actorID, firmID, requestID, loaded, clauseIDsJSON, valuesEnc)
		if err != nil || genID == 0 {
			return 0, err
		}

		return insertVaultDraftAndLink(ctx, actorID, firmID, genID, loaded, prep, level)
	})
}

func claimGenerationRow(ctx context.Context, actorID, firmID int64, requestID string, loaded loadedTemplate, clauseIDsJSON, valuesEnc string) (int64, error) {
	caseID, contactID := subjectIDs(loaded)
	rows, err := db.Select[int64](ctx, `INSERT INTO document_generations
		(firm_id, request_id, template_id, template_version_id, clause_version_ids,
		 legal_case_id, contact_id, values_encrypted, created_by_id)
		VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (firm_id, request_id) DO NOTHING RETURNING id`,
		firmID, requestID, loaded.template.ID, loaded.version.ID, clauseIDsJSON, caseID, contactID, valuesEnc, actorID)
	if err != nil || len(rows) == 0 {
		return 0, err
	}

	return rows[0], nil
}

func insertVaultDraftAndLink(ctx context.Context, actorID, firmID, genID int64, loaded loadedTemplate, prep vault.PreparedDocument, level string) (int64, error) {
	caseID, contactID := subjectIDs(loaded)
	vaultID, err := vault.InsertPrepared(ctx, prep, vault.NewDocument{
		Title: documentTitle(loaded.template.Name), Kind: loaded.template.DocumentType,
		LegalCaseID: caseID, ContactID: contactID, UploadedByID: &actorID, RecordUpload: true,
	}, nil)
	if err != nil {
		return 0, err
	}

	return vaultID, markVaultDraftAndLinkGeneration(ctx, actorID, firmID, vaultID, genID, level)
}

func subjectIDs(loaded loadedTemplate) (*int64, *int64) {
	var caseID, contactID *int64
	if loaded.resolved.Case != nil {
		caseID = &loaded.resolved.Case.ID
	}
	if loaded.resolved.Contact != nil {
		contactID = &loaded.resolved.Contact.ID
	}

	return caseID, contactID
}

func markVaultDraftAndLinkGeneration(ctx context.Context, actorID, firmID, vaultID, genID int64, level string) error {
	_, err := db.Exec(ctx, "UPDATE vault_documents SET lifecycle_state = 'rascunho', draft_author_id = ?, confidentiality_level = ? WHERE firm_id = ? AND id = ?",
		actorID, level, firmID, vaultID)
	if err != nil {
		return err
	}
	_, err = db.Exec(ctx, "UPDATE document_generations SET vault_document_id = ? WHERE id = ?", vaultID, genID)

	return err
}

func handleGenerationRace(ctx context.Context, user *models.User, firmID int64, requestID, storagePath string) (models.VaultDocument, error) {
	_ = vault.DiscardObject(ctx, storagePath)
	doc, ok, err := replayGeneration(ctx, user, firmID, requestID)
	if err != nil {
		return models.VaultDocument{}, err
	}
	if !ok {
		return models.VaultDocument{}, &web.Error{Status: http.StatusConflict, Message: "A geração ainda está em andamento. Tente novamente."}
	}

	return doc, nil
}

func finalizeGeneratedDraft(ctx context.Context, user *models.User, firmID, vaultID int64, loaded loadedTemplate) (models.VaultDocument, error) {
	if loaded.resolved.Case != nil {
		if err := legalcase.RecordView(ctx, loaded.resolved.Case, user.ID, legalcase.SurfaceVault); err != nil {
			return models.VaultDocument{}, err
		}
	}
	auditTemplateEvent(ctx, firmID, user.ID, "modelos.documento_gerado", "document_template", loaded.template.ID,
		map[string]any{"vault_document_id": vaultID, "template_version_id": loaded.version.ID})

	return model.Query[models.VaultDocument]().WhereEq("firm_id", firmID).WhereEq("id", vaultID).First(ctx)
}

func replayGeneration(ctx context.Context, user *models.User, firmID int64, requestID string) (models.VaultDocument, bool, error) {
	gen, err := model.Query[models.DocumentGeneration]().WhereEq("firm_id", firmID).WhereEq("request_id", requestID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.VaultDocument{}, false, nil
	}
	if err != nil {
		return models.VaultDocument{}, false, err
	}
	if gen.CreatedByID != user.ID {
		return models.VaultDocument{}, false, httperr.NotFound()
	}
	if gen.VaultDocumentID == nil {
		return models.VaultDocument{}, false, &web.Error{Status: http.StatusConflict, Message: "A geração ainda está em andamento. Tente novamente."}
	}

	return loadVisibleReplayDocument(ctx, user, firmID, *gen.VaultDocumentID)
}

func loadVisibleReplayDocument(ctx context.Context, user *models.User, firmID, vaultID int64) (models.VaultDocument, bool, error) {
	doc, err := model.Query[models.VaultDocument]().WhereEq("firm_id", firmID).WhereEq("id", vaultID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.VaultDocument{}, false, httperr.NotFound()
	}
	if err != nil {
		return models.VaultDocument{}, false, err
	}
	visible, err := vault.IsVisibleTo(ctx, &doc)
	if err != nil || !visible {
		return models.VaultDocument{}, false, httperr.NotFound()
	}

	return doc, true, nil
}

// InheritedLevel returns the stricter of caseLevel and firmDefault.
func InheritedLevel(caseLevel *string, firmDefault string) string {
	rank := levelRank(firmDefault)
	if caseLevel != nil {
		rank = max(rank, levelRank(*caseLevel))
	}
	switch rank {
	case 0:
		return models.LevelNormal
	case 1:
		return models.LevelConfidential
	default:
		return models.LevelSealed
	}
}

func levelRank(level string) int {
	switch level {
	case models.LevelConfidential:
		return 1
	case models.LevelSealed:
		return 2
	default:
		return 0
	}
}

func documentTitle(templateName string) string {
	runes := []rune("Minuta: " + strings.TrimSpace(templateName))
	if len(runes) > 200 {
		runes = runes[:200]
	}

	return string(runes)
}
