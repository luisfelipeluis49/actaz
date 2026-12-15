package obligations

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// ObligationView is a decrypted obligation row ready for display.
type ObligationView struct {
	ID                     int64      `json:"id"`
	Kind                   string     `json:"kind"`
	KindLabel              string     `json:"kind_label"`
	Title                  string     `json:"title"`
	Notes                  *string    `json:"notes"`
	LegalCaseID            *int64     `json:"legal_case_id"`
	ContactID              *int64     `json:"contact_id"`
	VaultDocumentID        *int64     `json:"vault_document_id"`
	DueOn                  date.Date  `json:"due_on"`
	OccurrenceIndex        int32      `json:"occurrence_index"`
	RecurrenceKind         string     `json:"recurrence_kind"`
	RecurrenceIntervalDays *int32     `json:"recurrence_interval_days"`
	RecurrenceEndsOn       *date.Date `json:"recurrence_ends_on"`
	LeadDays               []int64    `json:"lead_days"`
	ResponsibleUserID      *int64     `json:"responsible_user_id"`
	Status                 string     `json:"status"`
	SnoozedUntil           *date.Date `json:"snoozed_until"`
	SnoozeCount            int32      `json:"snooze_count"`
	Revision               int64      `json:"revision"`
}

// IsOpen reports whether the view represents an open obligation.
func (v ObligationView) IsOpen() bool {
	return v.Status == models.ObligationStatusAberta
}

// DocumentVisibleTo reports whether the viewer in ctx may see vault_document_id in firmID.
func DocumentVisibleTo(ctx context.Context, firmID, documentID int64) (bool, error) {
	doc, err := model.Query[models.VaultDocument]().
		WhereEq("firm_id", firmID).WhereEq("id", documentID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return false, nil
	}
	if err != nil {
		return false, err
	}

	return vault.IsVisibleTo(ctx, &doc)
}

// VisibleTo returns the firm's obligations visible to userID (case, document, and standalone rules).
func VisibleTo(ctx context.Context, userID, firmID int64) ([]models.DocumentObligation, error) {
	memberCtx, viewer, err := resolveViewerContext(ctx, userID, firmID)
	if err != nil || viewer.FirmID == 0 {
		return []models.DocumentObligation{}, err
	}
	rows, err := queryVisibleObligations(memberCtx, viewer, userID, firmID)
	if err != nil {
		return nil, err
	}

	return filterByDocumentVisibility(memberCtx, firmID, rows)
}

func resolveViewerContext(ctx context.Context, userID, firmID int64) (context.Context, legalcase.Viewer, error) {
	if m := tenancy.From(ctx); m != nil && m.Membership.UserID == userID && m.Firm.ID == firmID {
		v, ok := legalcase.ViewerOf(ctx)
		if !ok {
			return ctx, legalcase.Viewer{}, nil
		}
		return ctx, v, nil
	}
	member, err := tenancy.Resolve(ctx, userID, firmID)
	if err != nil || member == nil {
		return ctx, legalcase.Viewer{}, err
	}
	memberCtx := tenancy.With(ctx, member)
	v, _ := legalcase.ViewerOf(memberCtx)

	return memberCtx, v, nil
}

func queryVisibleObligations(ctx context.Context, viewer legalcase.Viewer, userID, firmID int64) ([]models.DocumentObligation, error) {
	visibleSQL, visibleArgs := viewer.VisibleCaseIDs(ctx)
	manager := tenancy.Can(ctx, models.PermissionManageObligations)
	q := model.Query[models.DocumentObligation]().WhereEq("firm_id", firmID)
	if manager {
		q = q.WhereRaw("(legal_case_id IS NULL OR legal_case_id IN ("+visibleSQL+"))", visibleArgs...)
	} else {
		args := append([]any{userID}, visibleArgs...)
		q = q.WhereRaw("((legal_case_id IS NULL AND responsible_user_id = ?) OR legal_case_id IN ("+visibleSQL+"))", args...)
	}

	return q.OrderBy("due_on").OrderBy("id").Get(ctx)
}

func filterByDocumentVisibility(ctx context.Context, firmID int64, rows []models.DocumentObligation) ([]models.DocumentObligation, error) {
	visible := make([]models.DocumentObligation, 0, len(rows))
	for _, row := range rows {
		if row.VaultDocumentID != nil {
			ok, err := DocumentVisibleTo(ctx, firmID, *row.VaultDocumentID)
			if err != nil {
				return nil, err
			}
			if !ok {
				continue
			}
		}
		visible = append(visible, row)
	}

	return visible, nil
}

// ViewsFor decrypts visible obligations for userID in firmID.
func ViewsFor(ctx context.Context, userID, firmID int64) ([]ObligationView, error) {
	rows, err := VisibleTo(ctx, userID, firmID)
	if err != nil {
		return nil, err
	}
	views := make([]ObligationView, 0, len(rows))
	for _, row := range rows {
		views = append(views, viewOf(row))
	}

	return views, nil
}

func viewOf(row models.DocumentObligation) ObligationView {
	var notes *string
	if row.NotesEncrypted != nil {
		v := row.NotesEncrypted.Value
		notes = &v
	}

	return ObligationView{
		ID: row.ID, Kind: row.Kind, KindLabel: KindLabel(row.Kind),
		Title: row.TitleEncrypted.Value, Notes: notes,
		LegalCaseID: row.LegalCaseID, ContactID: row.ContactID, VaultDocumentID: row.VaultDocumentID,
		DueOn: row.DueOn, OccurrenceIndex: row.OccurrenceIndex, RecurrenceKind: row.RecurrenceKind,
		RecurrenceIntervalDays: row.RecurrenceIntervalDays, RecurrenceEndsOn: row.RecurrenceEndsOn,
		LeadDays: LeadsOf(row), ResponsibleUserID: row.ResponsibleUserID, Status: row.Status,
		SnoozedUntil: row.SnoozedUntil, SnoozeCount: row.SnoozeCount, Revision: row.Revision,
	}
}

// IsActiveMember reports whether userID is an active, non-removed member of firmID.
func IsActiveMember(ctx context.Context, firmID, userID int64) (bool, error) {
	rows, err := db.Select[int64](ctx, `SELECT 1 FROM firm_user
		WHERE firm_id = ? AND user_id = ? AND active AND status = 'ativo' AND removed_at IS NULL LIMIT 1`,
		firmID, userID)

	return len(rows) > 0, err
}
