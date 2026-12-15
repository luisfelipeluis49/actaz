package obligations

import (
	"context"
	"net/http"
	"slices"
	"strconv"
	"strings"
	"unicode/utf8"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/sealed"
)

// NewObligation is the validated input to create an obligation.
type NewObligation struct {
	Kind                   string
	Title                  string
	Notes                  *string
	LegalCaseID            *int64
	ContactID              *int64
	VaultDocumentID        *int64
	DueOn                  date.Date
	RecurrenceKind         string
	RecurrenceIntervalDays *int32
	RecurrenceEndsOn       *date.Date
	LeadDays               []int64
	ResponsibleUserID      *int64
}

// Create validates input against firmID and inserts the obligation with its created event.
func Create(ctx context.Context, firmID, actorUserID int64, input NewObligation) (int64, error) {
	title, err := validateCreateInput(ctx, firmID, input)
	if err != nil {
		return 0, err
	}
	titleEnc, notesEnc, err := encryptCreateTexts(ctx, title, input.Notes)
	if err != nil {
		return 0, err
	}
	var id int64
	err = db.Transaction(ctx, func(txCtx context.Context) error {
		var txErr error
		id, txErr = insertObligation(txCtx, firmID, actorUserID, input, titleEnc, notesEnc)
		return txErr
	})

	return id, err
}

func validateCreateInput(ctx context.Context, firmID int64, input NewObligation) (string, error) {
	if !slices.Contains(models.ObligationKinds, input.Kind) {
		return "", httperr.Field("kind", "Selecione um tipo de vencimento válido.")
	}
	title := strings.TrimSpace(input.Title)
	if title == "" || utf8.RuneCountInString(title) > 255 {
		return "", httperr.Field("title", "Informe um título de até 255 caracteres.")
	}
	if input.Notes != nil && utf8.RuneCountInString(*input.Notes) > 2000 {
		return "", httperr.Field("notes", "As observações devem ter até 2000 caracteres.")
	}
	if err := validateRecurrence(input); err != nil {
		return "", err
	}

	return title, checkFirmLinks(ctx, firmID, input)
}

func encryptCreateTexts(ctx context.Context, title string, notes *string) (string, *string, error) {
	titleEnc, err := crypt.EncryptString(ctx, title)
	if err != nil {
		return "", nil, err
	}
	if notes == nil || strings.TrimSpace(*notes) == "" {
		return titleEnc, nil, nil
	}
	enc, err := crypt.EncryptString(ctx, strings.TrimSpace(*notes))
	if err != nil {
		return "", nil, err
	}

	return titleEnc, &enc, nil
}

const insertObligationSQL = `INSERT INTO document_obligations
	(firm_id, kind, title_encrypted, notes_encrypted, legal_case_id, contact_id, vault_document_id,
	 due_on, series_start_on, occurrence_index, recurrence_kind, recurrence_interval_days,
	 recurrence_ends_on, lead_days, responsible_user_id, status, created_by_user_id, updated_by_user_id)
	VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id`

func insertObligation(ctx context.Context, firmID, actorID int64, in NewObligation, titleEnc string, notesEnc *string) (int64, error) {
	id, err := db.SelectOne[int64](ctx, insertObligationSQL,
		firmID, in.Kind, titleEnc, notesEnc, in.LegalCaseID, in.ContactID, in.VaultDocumentID,
		in.DueOn, in.DueOn, in.RecurrenceKind, in.RecurrenceIntervalDays, in.RecurrenceEndsOn,
		joinLeadDays(in.LeadDays), in.ResponsibleUserID, models.ObligationStatusAberta, actorID, actorID)
	if err != nil {
		return 0, err
	}
	st := models.ObligationStatusAberta
	if err := logEvent(ctx, firmID, id, "created", nil, &st, actorID, nil); err != nil {
		return 0, err
	}
	_, err = models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: "document_obligation.created",
		SubjectType: SubjectType, SubjectID: &id,
		Metadata: map[string]any{"kind": in.Kind, "legal_case_id": in.LegalCaseID, "vault_document_id": in.VaultDocumentID},
	})

	return id, err
}

func joinLeadDays(leads []int64) string {
	parts := make([]string, len(leads))
	for i, v := range leads {
		parts[i] = strconv.FormatInt(v, 10)
	}

	return strings.Join(parts, ",")
}

func validateRecurrence(in NewObligation) error {
	switch in.RecurrenceKind {
	case models.RecurrenceNone, models.RecurrenceMonthly, models.RecurrenceYearly:
		if in.RecurrenceIntervalDays != nil {
			return httperr.Field("recurrence_interval_days", "Este tipo de recorrência não usa intervalo em dias.")
		}
	case models.RecurrenceCustomDays:
		if in.RecurrenceIntervalDays == nil || *in.RecurrenceIntervalDays < 1 || *in.RecurrenceIntervalDays > 3660 {
			return httperr.Field("recurrence_interval_days", "Informe um intervalo de 1 a 3660 dias.")
		}
	default:
		return httperr.Field("recurrence_kind", "Selecione uma recorrência válida.")
	}

	return validateRecurrenceEnd(in)
}

func validateRecurrenceEnd(in NewObligation) error {
	if in.RecurrenceEndsOn == nil {
		return nil
	}
	if in.RecurrenceKind == models.RecurrenceNone {
		return httperr.Field("recurrence_ends_on", "Informe a recorrência antes da data final.")
	}
	if in.RecurrenceEndsOn.Before(in.DueOn) {
		return httperr.Field("recurrence_ends_on", "A data final deve ser igual ou posterior ao vencimento.")
	}

	return nil
}

func checkFirmLinks(ctx context.Context, firmID int64, in NewObligation) error {
	links := []struct {
		table string
		id    *int64
	}{{"legal_cases", in.LegalCaseID}, {"contacts", in.ContactID}, {"vault_documents", in.VaultDocumentID}}
	for _, check := range links {
		if err := checkFirmLink(ctx, check.table, firmID, check.id); err != nil {
			return err
		}
	}
	if in.ResponsibleUserID == nil {
		return nil
	}
	ok, err := IsActiveMember(ctx, firmID, *in.ResponsibleUserID)
	if err == nil && !ok {
		return httperr.Field("responsible_user_id", "Escolha um membro ativo do escritório.")
	}

	return err
}

func checkFirmLink(ctx context.Context, table string, firmID int64, id *int64) error {
	if id == nil {
		return nil
	}
	rows, err := db.Select[int64](ctx, "SELECT 1 FROM "+table+" WHERE firm_id = ? AND id = ? LIMIT 1", firmID, *id)
	if err != nil {
		return err
	}
	if len(rows) == 0 {
		return httperr.NotFound()
	}

	return nil
}

func logEvent(ctx context.Context, firmID, obID int64, action string, from, to *string, actorID int64, reason *string) error {
	var reasonEnc *string
	if reason != nil {
		enc, err := crypt.EncryptString(ctx, *reason)
		if err != nil {
			return err
		}
		reasonEnc = &enc
	}
	_, err := db.Exec(ctx, `INSERT INTO document_obligation_events
		(firm_id, obligation_id, action, from_status, to_status, actor_user_id, reason_encrypted)
		VALUES (?, ?, ?, ?, ?, ?, ?)`,
		firmID, obID, action, from, to, actorID, reasonEnc)

	return err
}

// RotateEncryptedFields re-wraps encrypted obligation columns via sealed.Rotate.
func RotateEncryptedFields(ctx context.Context) (int64, error) {
	results, err := sealed.Rotate(ctx, sealed.Options{})
	if err != nil {
		return 0, err
	}
	var total int64
	for _, r := range results {
		if strings.HasPrefix(r.Name, "document_obligation") {
			total += r.Rewritten
		}
	}

	return total, nil
}

func conflictError(msg string) error {
	return &web.Error{Status: http.StatusConflict, Message: msg}
}
