package legalcase

import (
	"context"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

// Surfaces of a sealed case that log a view (#99, ADR 0017).
const (
	SurfaceDossier  = "dossier"
	SurfaceCaseEdit = "case_edit"
	// SurfacePublication is a publication linked to a sealed case being opened.
	SurfacePublication = "publication"
	// SurfacePublicationReview is a publication review page (#91).
	SurfacePublicationReview = "publication_review"
	// SurfaceDomicilioCommunication is a Domicílio communication page (#82).
	SurfaceDomicilioCommunication = "domicilio_communication"
	// SurfaceCrmConflicts is conflict-screening results disclosing a sealed case.
	SurfaceCrmConflicts = "crm_conflicts"
	// SurfaceVault is a Vault draft or document disclosing a sealed case.
	SurfaceVault = "vault"
	// SurfaceDeadline is a deadline detail page (#29).
	SurfaceDeadline = "deadline"
	// SurfaceFilingProof is a filing proof download (#29).
	SurfaceFilingProof = "filing_proof"
)

// RecordView logs one view of a sealed case by the user: ids, a surface name
// and a timestamp, never case text. It does nothing for an unsealed case. Call
// it once per page, after the visibility and policy checks passed.
func RecordView(ctx context.Context, c *models.LegalCase, userID int64, surface string) error {
	if !c.IsSealed {
		return nil
	}

	return RecordDisclosure(ctx, c.FirmID, c.ID, userID, surface)
}

// RecordDisclosure logs a disclosure after a query verified the case is sealed and visible.
func RecordDisclosure(ctx context.Context, firmID, caseID, userID int64, surface string) error {
	_, err := db.Exec(ctx, `INSERT INTO sealed_case_views (firm_id, legal_case_id, user_id, surface, viewed_at)
		VALUES (?, ?, ?, ?, now() AT TIME ZONE 'utc')`, firmID, caseID, userID, surface)

	return err
}

// RecordOpen logs that a member opened a confidential (not sealed) case.
func RecordOpen(ctx context.Context, c *models.LegalCase, userID int64, purpose *string) error {
	if c.IsSealed || c.ConfidentialityLevel != models.LevelConfidential {
		return nil
	}
	_, err := db.Exec(ctx, `INSERT INTO confidential_access_logs
		(firm_id, resource_type, resource_id, legal_case_id, user_id, action, purpose)
		VALUES (?, 'legal_case', ?, ?, ?, 'open', ?)`, c.FirmID, c.ID, c.ID, userID, purpose)

	return err
}

type levelRow struct {
	Level string `db:"default_case_confidentiality_level"`
}

// DefaultLevel is the level a new case gets when the form names none: the
// firm's security policy, "confidencial" without one.
func DefaultLevel(ctx context.Context, firmID int64) (string, error) {
	rows, err := db.Select[levelRow](ctx,
		"SELECT default_case_confidentiality_level FROM firm_security_policies WHERE firm_id = ? LIMIT 1", firmID)
	if err != nil || len(rows) == 0 {
		return models.LevelConfidential, err
	}

	return rows[0].Level, nil
}
