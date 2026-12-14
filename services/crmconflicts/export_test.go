package crmconflicts

import (
	"context"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

// LoadCaseOpponentCandidate loads a single case_opponent candidate row for disclosure tests.
func LoadCaseOpponentCandidate(ctx context.Context, firmID, contactID, cursor int64) (int64, bool, string, error) {
	rows, err := candidatePage(ctx, srcCaseOpponent, firmID, contactID, cursor, 1)
	if err != nil || len(rows) == 0 {
		return 0, false, "", err
	}
	row := rows[0]
	var name string
	if row.Name != nil {
		name = *row.Name
	}

	return row.ID, row.Sealed, name, nil
}

// DiscloseHitsForTest invokes discloseHits with a resolved viewer for unit-level TOCTOU tests.
func DiscloseHitsForTest(ctx context.Context, opp models.Opportunity, actorUserID int64, caseID int64, wasSealed bool, name string, initiallyVisible map[int64]bool, redactSealed bool) (Screening, map[string]any, error) {
	viewer, err := legalcase.ViewerFor(ctx, actorUserID, opp.FirmID)
	if err != nil {
		return Screening{}, nil, err
	}
	matched := []matchedCandidate{{
		ID:        caseID,
		Source:    srcCaseOpponent,
		Label:     "case_opponent",
		WasSealed: wasSealed,
		Name:      name,
		Hits:      []hitRecord{{Fingerprints: []string{"fixture"}, Kind: ExactName}},
	}}

	return discloseHits(ctx, opp, viewer, matched, initiallyVisible, redactSealed)
}
