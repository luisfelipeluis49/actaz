package crmconflicts

import (
	"context"
	"encoding/json"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/sealed"
)

// StaleMessage is returned when screening results changed before clearance.
const StaleMessage = "Os resultados mudaram. Verifique os conflitos novamente antes de liberar."

// PartySummary is one opposing party row returned in the conflict state payload.
type PartySummary struct {
	ID          int64  `db:"id" json:"id"`
	Name        string `db:"name" json:"name"`
	HasDocument bool   `db:"has_document" json:"has_document"`
}

// Parties returns the opposing parties recorded on opportunity, in insertion order.
func Parties(ctx context.Context, firmID, opportunityID int64) ([]PartySummary, error) {
	rows, err := db.Select[PartySummary](ctx, `SELECT id, name, document_index IS NOT NULL AS has_document
		FROM opportunity_opposing_parties WHERE firm_id = ? AND opportunity_id = ? ORDER BY id`, firmID, opportunityID)
	if rows == nil {
		rows = []PartySummary{}
	}

	return rows, err
}

// DocumentIndex returns the firm-scoped blind index for normalized CPF/CNPJ digits.
func DocumentIndex(ctx context.Context, firmID int64, digits string) (string, error) {
	return sealed.IndexOf(ctx, sealed.LabelConflictDocument, firmID, digits)
}

// RecordClearance persists an append-only encrypted conflict clearance and marks disclosed hits cleared.
func RecordClearance(ctx context.Context, opp models.Opportunity, actorUserID int64, screening Screening, justification string) (Report, error) {
	enc, err := crypt.From(ctx)
	if err != nil {
		return Report{}, err
	}
	encrypted, err := crypt.NewEncrypted(justification).Encrypt(enc)
	if err != nil {
		return Report{}, err
	}
	rawFps, _ := json.Marshal(screening.Fingerprints)
	id, err := db.SelectOne[int64](ctx, `INSERT INTO conflict_clearances (firm_id, opportunity_id, actor_user_id, fingerprints, justification)
		VALUES (?, ?, ?, ?::jsonb, ?) RETURNING id`, opp.FirmID, opp.ID, actorUserID, string(rawFps), encrypted)
	if err != nil {
		return Report{}, err
	}
	if err := Log(ctx, opp, actorUserID, "opportunity.conflict_cleared", map[string]any{"clearance_id": id}); err != nil {
		return Report{}, err
	}
	return clearedReport(screening.Report), nil
}

func clearedReport(report Report) Report {
	unresolved := false
	for i := range report.Hits {
		if report.Hits[i].Kind != nil {
			report.Hits[i].Cleared = true
		}
		if !report.Hits[i].Cleared {
			unresolved = true
		}
	}
	report.Unresolved = unresolved
	report.CanClear = false
	report.Snapshot = ""

	return report
}

// RecordDisclosures logs sealed-case disclosures surfaced on the conflict report.
func (r Report) RecordDisclosures(ctx context.Context, firmID, actorUserID int64) error {
	for caseID := range r.SealedDisclosures {
		if err := legalcase.RecordDisclosure(ctx, firmID, caseID, actorUserID, legalcase.SurfaceCrmConflicts); err != nil {
			return err
		}
	}

	return nil
}
