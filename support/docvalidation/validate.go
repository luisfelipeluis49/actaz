package docvalidation

import (
	"context"
	"database/sql"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"github.com/luisfelipeluis49/actaz/services/agentrouting"
	"github.com/luisfelipeluis49/actaz/services/agents"
	"strings"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// ValidateDispatchOutcome describes how a validation request was routed.
type ValidateDispatchOutcome string

const (
	OutcomeQueued ValidateDispatchOutcome = "queued"
	OutcomeManual ValidateDispatchOutcome = "manual"
	OutcomeSealed ValidateDispatchOutcome = "sealed"
)

const defaultMaxInlineBytes = 10 * 1024 * 1024

// Validate authorizes, checks sealed-case/AI gates, and either records manual/sealed outcome or queues AI validation.
func Validate(ctx context.Context, geminiConfigured bool, user *models.User, req *models.DocumentRequirement, doc *models.VaultDocument) (ValidateDispatchOutcome, error) {
	ctx, err := authorizeValidate(ctx, user, req)
	if err != nil {
		return "", err
	}
	if invalidVaultLink(req, doc) {
		return "", httperr.NotFound()
	}
	if doc.ConfidentialityLevel == models.LevelSealed {
		return OutcomeSealed, recordNonAIResult(ctx, req, doc.ID, &user.ID, "sealed", "requer_atencao", true, "Documento sigiloso: não é enviado ao provedor de IA.")
	}

	return validateAgainstCaseAndGate(ctx, geminiConfigured, user, req, doc)
}

func authorizeValidate(ctx context.Context, user *models.User, req *models.DocumentRequirement) (context.Context, error) {
	if user == nil {
		return ctx, httperr.Forbidden()
	}
	ctx, err := ensureMemberCtx(ctx, user.ID, req.FirmID)
	if err != nil {
		return ctx, err
	}
	if !tenancy.Can(ctx, policies.PermissionValidateDocuments) {
		return ctx, httperr.Forbidden()
	}

	return ctx, nil
}

func ensureMemberCtx(ctx context.Context, userID, firmID int64) (context.Context, error) {
	if m := tenancy.From(ctx); m != nil && m.Membership.UserID == userID && m.Firm.ID == firmID {
		return ctx, nil
	}
	member, err := tenancy.Resolve(ctx, userID, firmID)
	if err != nil {
		return ctx, err
	}
	if member == nil {
		return ctx, httperr.NotFound()
	}

	return tenancy.With(ctx, member), nil
}

func invalidVaultLink(req *models.DocumentRequirement, doc *models.VaultDocument) bool {
	return doc.FirmID != req.FirmID || doc.DeletedAt != nil || doc.ErasedAt != nil ||
		(doc.LegalCaseID != nil && *doc.LegalCaseID != req.LegalCaseID)
}

func validateAgainstCaseAndGate(ctx context.Context, geminiConfigured bool, user *models.User, req *models.DocumentRequirement, doc *models.VaultDocument) (ValidateDispatchOutcome, error) {
	c, err := findVisibleCaseForUser(ctx, req.LegalCaseID)
	if err != nil {
		return "", err
	}
	if c.IsSealed {
		return OutcomeSealed, recordNonAIResult(ctx, req, doc.ID, &user.ID, "sealed", "requer_atencao", true, "Processo em segredo de justiça: documentos não são enviados ao provedor de IA.")
	}
	firm, err := model.Find[models.Firm](ctx, req.FirmID)
	if err != nil {
		return "", httperr.NotFound()
	}
	if !EffectiveErpAIEnabled(geminiConfigured, &firm) {
		return OutcomeManual, recordNonAIResult(ctx, req, doc.ID, &user.ID, "manual", "recebido", true, "IA no ERP desabilitada: validação manual necessária.")
	}

	return queueAIValidation(ctx, &user.ID, req, doc.ID)
}

func findVisibleCaseForUser(ctx context.Context, caseID int64) (*models.LegalCase, error) {
	if !tenancy.Can(ctx, policies.PermissionCasesView) {
		return nil, httperr.NotFound()
	}
	c, err := legalcase.FindVisible(ctx, caseID)
	if err != nil {
		return nil, httperr.NotFound()
	}

	return c, nil
}

func queueAIValidation(ctx context.Context, userID *int64, req *models.DocumentRequirement, docID int64) (ValidateDispatchOutcome, error) {
	if err := updateRequirementState(ctx, req, docID, "em_validacao", false); err != nil {
		return "", err
	}
	fn := currentDispatcher()
	if fn == nil {
		return OutcomeQueued, nil
	}

	return OutcomeQueued, fn(ctx, req.FirmID, userID, req.ID, docID)
}

// FallbackManualIfPending marks a pending validation as manual when AI is unavailable at job runtime.
func FallbackManualIfPending(ctx context.Context, userID *int64, req *models.DocumentRequirement, docID int64) error {
	return recordNonAIResultIfCurrent(ctx, req, docID, userID, "manual", "recebido", true, "IA no ERP desabilitada: validação manual necessária.")
}

// MarkMissingDocumentIfPending moves a stale em_validacao requirement to requer_atencao when the document vanished.
func MarkMissingDocumentIfPending(ctx context.Context, firmID, reqID, docID int64) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		ok, err := lockIsCurrent(ctx, firmID, reqID, docID)
		if err != nil || !ok {
			return err
		}
		_, err = db.Exec(ctx, "UPDATE document_requirements SET status = 'requer_atencao', manual_validation = FALSE, updated_at = ? WHERE firm_id = ? AND id = ?",
			date.Now(ctx).UTC(), firmID, reqID)
		return err
	})
}

// ExecuteValidation runs the LLM validation pipeline inside a job with stale-state and sealed-case guards.
func ExecuteValidation(ctx context.Context, provider Provider, user *models.User, req *models.DocumentRequirement, doc *models.VaultDocument, today date.Date) error {
	reqBy := userIDPtr(user)
	if req.Status != "em_validacao" || req.VaultDocumentID == nil || *req.VaultDocumentID != doc.ID {
		return nil
	}
	if doc.FirmID != req.FirmID || doc.DeletedAt != nil || doc.ErasedAt != nil {
		return recordNonAIResultIfCurrent(ctx, req, doc.ID, reqBy, "error", "requer_atencao", false, "Documento removido ou eliminado do Cofre.")
	}

	return executeAfterCaseCheck(ctx, provider, user, reqBy, req, doc, today)
}

func executeAfterCaseCheck(ctx context.Context, provider Provider, user *models.User, reqBy *int64, req *models.DocumentRequirement, doc *models.VaultDocument, today date.Date) error {
	if doc.ConfidentialityLevel == models.LevelSealed {
		return recordNonAIResultIfCurrent(ctx, req, doc.ID, reqBy, "sealed", "requer_atencao", true, "Documento sigiloso: não é enviado ao provedor de IA.")
	}
	ok, err := verifyOpenCaseForJob(ctx, user, reqBy, req, doc)
	if err != nil || !ok {
		return err
	}

	return runProviderValidation(ctx, provider, reqBy, req, doc, today)
}

func verifyOpenCaseForJob(ctx context.Context, user *models.User, reqBy *int64, req *models.DocumentRequirement, doc *models.VaultDocument) (bool, error) {
	if doc.LegalCaseID != nil && *doc.LegalCaseID != req.LegalCaseID {
		return false, recordNonAIResultIfCurrent(ctx, req, doc.ID, reqBy, "error", "requer_atencao", false, "Documento vinculado a processo divergente.")
	}
	c, err := loadCaseForJob(ctx, user, req.FirmID, req.LegalCaseID)
	if err != nil {
		return false, recordNonAIResultIfCurrent(ctx, req, doc.ID, reqBy, "error", "requer_atencao", false, "Processo não encontrado ou sem permissão de visualização.")
	}
	if c.IsSealed {
		return false, recordNonAIResultIfCurrent(ctx, req, doc.ID, reqBy, "sealed", "requer_atencao", true, "Processo em segredo de justiça: documentos não são enviados ao provedor de IA.")
	}

	return true, nil
}

func loadCaseForJob(ctx context.Context, user *models.User, firmID, caseID int64) (*models.LegalCase, error) {
	if user != nil {
		memberCtx, err := ensureMemberCtx(ctx, user.ID, firmID)
		if err != nil {
			return nil, err
		}
		if !tenancy.Can(memberCtx, policies.PermissionCasesView) {
			return nil, httperr.NotFound()
		}
		return legalcase.FindVisible(memberCtx, caseID)
	}
	c, err := model.Query[models.LegalCase]().WhereEq("firm_id", firmID).WhereEq("id", caseID).First(ctx)

	return &c, err
}

func runProviderValidation(ctx context.Context, provider Provider, reqBy *int64, req *models.DocumentRequirement, doc *models.VaultDocument, today date.Date) error {
	contactName, part, ok, err := preparePromptInputs(ctx, reqBy, req, doc)
	if err != nil || !ok {
		return err
	}
	completion, failure, err := completeRouted(ctx, provider, req, buildCompletionRequest(req, contactName, part))
	if err != nil {
		return err
	}
	if failure != "" {
		return recordNonAIResultIfCurrent(ctx, req, doc.ID, reqBy, "error", "requer_atencao", false, failure)
	}

	return parseAndStoreCompletion(ctx, reqBy, req, doc, completion, today)
}

const msgProviderFailed = "Falha ao consultar o provedor de IA para validação do documento."

// completeRouted routes the call under the firm's limits, runs it and records
// its tokens. A non-empty failure is the pt-BR reason the check could not run.
func completeRouted(ctx context.Context, provider Provider, req *models.DocumentRequirement, request CompletionRequest) (Completion, string, error) {
	inputChars := 0
	for _, message := range request.Messages {
		for _, part := range message.Parts {
			inputChars += len(part.Data)
		}
	}
	decision, refusal, err := routeValidation(ctx, req.FirmID, inputChars)
	if err != nil || refusal != nil {
		return Completion{}, refusalMessage(refusal), err
	}
	request.Tier = string(decision.Tier)
	completion, err := provider.Complete(ctx, request)
	if err != nil {
		return Completion{}, msgProviderFailed, nil
	}

	return completion, "", recordUsage(ctx, req.FirmID, decision.Tier, completion)
}

func refusalMessage(refusal *agentrouting.Blocked) string {
	if refusal == nil {
		return ""
	}

	return refusal.MessagePT()
}

// routeValidation picks the model tier under the firm's AI limits and monthly
// budget, exactly as every other LLM call of the ERP does.
func routeValidation(ctx context.Context, firmID int64, inputChars int) (agentrouting.Decision, *agentrouting.Blocked, error) {
	settings := agentrouting.DefaultSettings()
	if firm, err := model.Find[models.Firm](ctx, firmID); err == nil {
		settings = agentrouting.SettingsFromFirm(&firm)
	}
	usage, err := agentrouting.LoadUsage(ctx, firmID)
	if err != nil {
		return agentrouting.Decision{}, nil, err
	}
	features := agentrouting.DefaultFeatures()
	features.EstimatedInputChars, features.HasAttachments = inputChars, true
	decision, refusal := agentrouting.Select(agentrouting.ValidacaoDocumento, features, settings, usage)

	return decision, refusal, nil
}

// recordUsage stores the call's tokens in the firm's monthly usage.
func recordUsage(ctx context.Context, firmID int64, tier agents.Tier, completion Completion) error {
	tokens := uint64(0)
	if completion.Usage != nil && completion.Usage.TotalTokens != nil && *completion.Usage.TotalTokens > 0 {
		tokens = uint64(*completion.Usage.TotalTokens)
	}
	usedModel := completion.Model

	return agentrouting.RecordUsageEvent(ctx, firmID, agentrouting.ValidacaoDocumento, tier, &usedModel, tokens)
}

func preparePromptInputs(ctx context.Context, reqBy *int64, req *models.DocumentRequirement, doc *models.VaultDocument) (string, ContentPart, bool, error) {
	contact, err := model.Query[models.Contact]().WhereEq("firm_id", req.FirmID).WhereEq("id", req.ContactID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return "", ContentPart{}, false, recordNonAIResultIfCurrent(ctx, req, doc.ID, reqBy, "error", "requer_atencao", false, "Contato vinculado não encontrado para conferência de titularidade.")
	}
	if err != nil {
		return "", ContentPart{}, false, err
	}

	return loadMediaPart(ctx, reqBy, req, doc, contact.Name)
}

func loadMediaPart(ctx context.Context, reqBy *int64, req *models.DocumentRequirement, doc *models.VaultDocument, contactName string) (string, ContentPart, bool, error) {
	bytes, err := vault.Contents(ctx, doc)
	if err != nil {
		return "", ContentPart{}, false, recordNonAIResultIfCurrent(ctx, req, doc.ID, reqBy, "error", "requer_atencao", false, "Falha ao ler ou descriptografar o documento no Cofre.")
	}
	part, ok := contentPartForDocument(doc.MimeType, bytes)
	if !ok {
		return "", ContentPart{}, false, recordNonAIResultIfCurrent(ctx, req, doc.ID, reqBy, "error", "requer_atencao", false, "Formato de arquivo não suportado para validação automática por IA.")
	}

	return contactName, part, true, nil
}

func buildCompletionRequest(req *models.DocumentRequirement, contactName string, part ContentPart) CompletionRequest {
	userPrompt := buildUserPrompt(req, contactName)

	return CompletionRequest{
		Tier:               "fast",
		Temperature:        0.0,
		MaxOutputTokens:    1024,
		ResponseJSONSchema: true,
		Messages: []Message{
			{Role: "system", Content: systemValidationPrompt},
			{Role: "user", Content: userPrompt, Parts: []ContentPart{{Kind: "text", Text: userPrompt}, part}},
		},
	}
}

const systemValidationPrompt = `Você é um assistente de triagem documental de um escritório de advocacia brasileiro. ` +
	`Analise o documento enviado em português (pt-BR). Extraia apenas o que estiver visível. ` +
	`Para qualquer informação ilegível ou ausente, informe "indeterminado" (ou null em datas) e nunca invente dados.`

func buildUserPrompt(req *models.DocumentRequirement, contactName string) string {
	ageHint := "Sem limite específico de idade."
	if req.MaxAgeDays != nil {
		ageHint = fmt.Sprintf("Idade máxima prevista pelo escritório: %d dias (apenas para referência; o sistema calculará a idade).", *req.MaxAgeDays)
	}

	return fmt.Sprintf("Analise o documento anexado para conferência cadastral.\nTipo esperado: %s (%s).\nNome do titular esperado (contato): %s\n%s\nResponda estritamente conforme o esquema JSON.",
		models.ExpectedKindLabelPT(req.ExpectedKind), req.ExpectedKind, contactName, ageHint)
}

func parseAndStoreCompletion(ctx context.Context, reqBy *int64, req *models.DocumentRequirement, doc *models.VaultDocument, comp Completion, today date.Date) error {
	if len(comp.Content) > MaxModelOutputBytes {
		return recordNonAIResultIfCurrent(ctx, req, doc.ID, reqBy, "error", "requer_atencao", false, "Resposta do provedor de IA excedeu o tamanho máximo permitido.")
	}
	var parsed ModelValidationOutput
	if err := json.Unmarshal([]byte(strings.TrimSpace(comp.Content)), &parsed); err != nil {
		return recordNonAIResultIfCurrent(ctx, req, doc.ID, reqBy, "error", "requer_atencao", false, "Resposta do provedor de IA em formato inesperado; realize conferência manual.")
	}
	eval := EvaluateFindings(req.ExpectedKind, req.MaxAgeDays, parsed, today)

	return persistEvaluationResult(ctx, reqBy, req, doc.ID, comp, eval)
}

func persistEvaluationResult(ctx context.Context, reqBy *int64, req *models.DocumentRequirement, docID int64, comp Completion, eval DeterministicEvaluation) error {
	issuesEnc, summaryEnc, err := encryptEvalText(ctx, eval.Issues, eval.Summary)
	if err != nil {
		return err
	}
	nextStatus := nextEvalStatus(eval.Outcome)

	return db.Transaction(ctx, func(ctx context.Context) error {
		if err := maybeAdvanceRequirementState(ctx, req, docID, nextStatus); err != nil {
			return err
		}

		return insertEvalRow(ctx, reqBy, req, docID, comp, eval, issuesEnc, summaryEnc)
	})
}

func maybeAdvanceRequirementState(ctx context.Context, req *models.DocumentRequirement, docID int64, status string) error {
	ok, err := lockIsCurrent(ctx, req.FirmID, req.ID, docID)
	if err != nil || !ok {
		return err
	}

	return updateRequirementState(ctx, req, docID, status, false)
}

func nextEvalStatus(outcome string) string {
	if outcome == "ok" {
		return "recebido"
	}

	return "requer_atencao"
}

func insertEvalRow(ctx context.Context, reqBy *int64, req *models.DocumentRequirement, docID int64, comp Completion, eval DeterministicEvaluation, issuesEnc, summaryEnc string) error {
	res := buildValidationResultRow(reqBy, req, docID, comp, eval, issuesEnc, summaryEnc)

	return model.Create(ctx, &res)
}

func buildValidationResultRow(reqBy *int64, req *models.DocumentRequirement, docID int64, comp Completion, eval DeterministicEvaluation, issuesEnc, summaryEnc string) models.DocumentValidationResult {
	var inTok, outTok, thTok, totTok *int64
	if comp.Usage != nil {
		inTok, outTok, thTok, totTok = comp.Usage.InputTokens, comp.Usage.OutputTokens, comp.Usage.ThoughtTokens, comp.Usage.TotalTokens
	}
	sumEnc := crypt.Encrypted[string]{Value: summaryEnc}

	return models.DocumentValidationResult{
		FirmID: req.FirmID, RequirementID: req.ID, VaultDocumentID: docID, RequestedByID: reqBy,
		Outcome: eval.Outcome, DetectedKind: eval.DetectedKind, KindMatches: eval.KindMatches, Legibility: eval.Legibility,
		DetectedIssueDate: eval.DetectedIssueDate, DetectedExpiryDate: eval.DetectedExpiryDate, AgeDays: eval.AgeDays,
		WithinMaxAge: eval.WithinMaxAge, HolderNameMatches: eval.HolderNameMatches, Completeness: eval.Completeness,
		Confidence: eval.Confidence, IssuesJSONEncrypted: crypt.Encrypted[string]{Value: issuesEnc},
		SummaryEncrypted: &sumEnc, Provider: optStr(comp.Provider), Model: optStr(comp.Model),
		FinishReason: comp.FinishReason, InputTokens: inTok, OutputTokens: outTok, ThoughtTokens: thTok, TotalTokens: totTok, RequestID: comp.RequestID,
	}
}

func recordNonAIResult(ctx context.Context, req *models.DocumentRequirement, docID int64, reqBy *int64, outcome, status string, manual bool, msg string) error {
	issuesEnc, summaryEnc, err := encryptEvalText(ctx, []string{msg}, msg)
	if err != nil {
		return err
	}

	return db.Transaction(ctx, func(ctx context.Context) error {
		if err := updateRequirementState(ctx, req, docID, status, manual); err != nil {
			return err
		}
		return insertNonAIRow(ctx, req, docID, reqBy, outcome, issuesEnc, summaryEnc)
	})
}

func recordNonAIResultIfCurrent(ctx context.Context, req *models.DocumentRequirement, docID int64, reqBy *int64, outcome, status string, manual bool, msg string) error {
	issuesEnc, summaryEnc, err := encryptEvalText(ctx, []string{msg}, msg)
	if err != nil {
		return err
	}

	return db.Transaction(ctx, func(ctx context.Context) error {
		ok, err := lockIsCurrent(ctx, req.FirmID, req.ID, docID)
		if err != nil || !ok {
			return err
		}
		if err := updateRequirementState(ctx, req, docID, status, manual); err != nil {
			return err
		}
		return insertNonAIRow(ctx, req, docID, reqBy, outcome, issuesEnc, summaryEnc)
	})
}

func insertNonAIRow(ctx context.Context, req *models.DocumentRequirement, docID int64, reqBy *int64, outcome, issuesEnc, summaryEnc string) error {
	sumEnc := crypt.Encrypted[string]{Value: summaryEnc}
	res := models.DocumentValidationResult{
		FirmID: req.FirmID, RequirementID: req.ID, VaultDocumentID: docID, RequestedByID: reqBy,
		Outcome: outcome, DetectedKind: "indeterminado", Legibility: "indeterminado",
		HolderNameMatches: "indeterminado", Completeness: "indeterminado", Confidence: "indeterminado",
		IssuesJSONEncrypted: crypt.Encrypted[string]{Value: issuesEnc}, SummaryEncrypted: &sumEnc,
	}

	return model.Create(ctx, &res)
}

type lockedReqState struct {
	Status          string `db:"status"`
	VaultDocumentID *int64 `db:"vault_document_id"`
}

func lockIsCurrent(ctx context.Context, firmID, reqID, expectedDocID int64) (bool, error) {
	row, err := db.SelectOne[lockedReqState](ctx, "SELECT status, vault_document_id FROM document_requirements WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, reqID)
	if errors.Is(err, sql.ErrNoRows) {
		return false, nil
	}

	return row.Status == "em_validacao" && row.VaultDocumentID != nil && *row.VaultDocumentID == expectedDocID, err
}

func updateRequirementState(ctx context.Context, req *models.DocumentRequirement, docID int64, status string, manual bool) error {
	now := date.Now(ctx).UTC()
	req.VaultDocumentID, req.Status, req.ManualValidation, req.UpdatedAt = &docID, status, manual, now
	_, err := db.Exec(ctx, `UPDATE document_requirements SET vault_document_id = ?, status = ?, manual_validation = ?, updated_at = ?
		WHERE firm_id = ? AND id = ?`, docID, status, manual, now, req.FirmID, req.ID)

	return err
}

func encryptEvalText(ctx context.Context, issues []string, summary string) (string, string, error) {
	raw, err := json.Marshal(issues)
	if err != nil {
		return "", "", err
	}
	issuesEnc, err := crypt.EncryptString(ctx, string(raw))
	if err != nil {
		return "", "", err
	}
	summaryEnc, err := crypt.EncryptString(ctx, summary)

	return issuesEnc, summaryEnc, err
}

func contentPartForDocument(mimeType string, data []byte) (ContentPart, bool) {
	if len(data) == 0 || len(data) > defaultMaxInlineBytes {
		return ContentPart{}, false
	}
	b64 := base64.StdEncoding.EncodeToString(data)
	if mimeType == "application/pdf" {
		return ContentPart{Kind: "document", MimeType: mimeType, Data: b64}, true
	}
	if strings.HasPrefix(mimeType, "image/") {
		return ContentPart{Kind: "image", MimeType: mimeType, Data: b64}, true
	}

	return ContentPart{}, false
}

func userIDPtr(u *models.User) *int64 {
	if u == nil {
		return nil
	}

	return &u.ID
}

func optStr(s string) *string {
	if s == "" {
		return nil
	}

	return &s
}
