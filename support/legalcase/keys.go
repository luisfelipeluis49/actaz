package legalcase

import (
	"context"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/sealed"
)

// KeyRotators returns the sealed.ServiceRotator for legal_cases
// (sealed_text, portal_status_summary_encrypted, secrecy_lift_decision, and
// case_number_index).
func KeyRotators() []sealed.ServiceRotator {
	return []sealed.ServiceRotator{{Name: "legal_cases", Run: rotateCases}}
}

type caseKeyRow struct {
	ID                  int64                             `db:"id"`
	FirmID              int64                             `db:"firm_id"`
	IsSealed            bool                              `db:"is_sealed"`
	CaseNumber          *string                           `db:"case_number"`
	CaseNumberIndex     *string                           `db:"case_number_index"`
	SealedText          *crypt.Encrypted[models.CaseText] `db:"sealed_text"`
	SecrecyLiftDecision *crypt.Encrypted[string]          `db:"secrecy_lift_decision"`
	PortalStatusSummary *crypt.Encrypted[string]          `db:"portal_status_summary_encrypted"`
}

func (caseKeyRow) TableName() string { return "legal_cases" }

func (c *caseKeyRow) caseNumber() *string {
	if c.IsSealed && c.SealedText != nil {
		return c.SealedText.Value.CaseNumber
	}

	return c.CaseNumber
}

func rotateCases(ctx context.Context, dryRun bool) (int64, error) {
	rows, err := db.Select[caseKeyRow](ctx, `SELECT id, firm_id, is_sealed, case_number, case_number_index,
		sealed_text, secrecy_lift_decision, portal_status_summary_encrypted
		FROM legal_cases ORDER BY id FOR UPDATE`)
	if err != nil {
		return 0, err
	}
	var count int64
	for i := range rows {
		changed, err := rotateOneCase(ctx, &rows[i], dryRun)
		if err != nil {
			return count, err
		}
		if changed {
			count++
		}
	}

	return count, nil
}

func rotateOneCase(ctx context.Context, c *caseKeyRow, dryRun bool) (bool, error) {
	index, err := CNJIndex(ctx, c.FirmID, c.caseNumber())
	if err != nil {
		return false, err
	}
	vals := staleCaseValues(c, index)
	if len(vals) == 0 {
		return false, nil
	}
	if dryRun {
		return true, nil
	}

	return true, model.Update(ctx, c, vals)
}

func staleCaseValues(c *caseKeyRow, index *string) db.Values {
	vals := db.Values{}
	if c.SealedText != nil && c.SealedText.UsesPreviousKey() {
		enc := crypt.NewEncrypted(c.SealedText.Value)
		vals["sealed_text"] = &enc
	}
	if c.PortalStatusSummary != nil && c.PortalStatusSummary.UsesPreviousKey() {
		enc := crypt.NewEncrypted(c.PortalStatusSummary.Value)
		vals["portal_status_summary_encrypted"] = &enc
	}
	if c.SecrecyLiftDecision != nil && c.SecrecyLiftDecision.UsesPreviousKey() {
		enc := crypt.NewEncrypted(c.SecrecyLiftDecision.Value)
		vals["secrecy_lift_decision"] = &enc
	}
	if !sameIndex(c.CaseNumberIndex, index) {
		vals["case_number_index"] = index
	}

	return vals
}

func sameIndex(a, b *string) bool {
	if a == nil && b == nil {
		return true
	}
	if a == nil || b == nil {
		return false
	}

	return sealed.Equal(*a, *b)
}
