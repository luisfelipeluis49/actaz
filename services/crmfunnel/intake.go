// Package crmfunnel holds the funnel rules: stages, opportunities and the
// distribution of a new lead to a lawyer.
package crmfunnel

import (
	"context"
	"time"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmfollowups"
)

// IntakeTitle names the opportunity opened for a new lead.
const IntakeTitle = "Atendimento inicial"

// LockFunnel serializes stage changes and writes that place opportunities into
// stages (ADR 0023 lock order: firm, contact, membership, opportunity, then
// follow-ups).
func LockFunnel(ctx context.Context, firmID int64) error {
	_, err := db.SelectOne[int64](ctx, "SELECT id FROM firms WHERE id = ? FOR NO KEY UPDATE", firmID)

	return err
}

// candidate is the lawyer the distribution picked.
type candidate struct {
	ID    int64 `db:"id"`
	Score int64 `db:"score"`
	Count int64 `db:"candidate_count"`
}

const candidateSQL = `WITH eligible AS MATERIALIZED (
	SELECT member.id, member.last_assigned_at, preference.exact
	FROM firm_user AS member
	JOIN firms AS firm ON firm.id = member.firm_id AND firm.crm_auto_distribution_enabled
	JOIN profiles AS profile ON profile.id = member.profile_id
	CROSS JOIN LATERAL (
		SELECT bool_or(area.practice_area = ?) AS exact
		FROM firm_user_practice_areas AS area
		WHERE area.firm_id = member.firm_id AND area.firm_user_id = member.id
		  AND area.practice_area IN (?, 'outro')
	) AS preference
	WHERE member.firm_id = ? AND member.active AND preference.exact IS NOT NULL
	  AND profile.name IN ('Administrator', 'AutonomousLawyer')
	ORDER BY member.id
	FOR UPDATE OF member
)
SELECT eligible.id,
	(SELECT count(*) FROM opportunities AS opportunity
	 WHERE opportunity.firm_id = ? AND opportunity.responsible_member_id = eligible.id
	   AND opportunity.status = 'open') AS score,
	count(*) OVER (PARTITION BY eligible.exact) AS candidate_count
FROM eligible
ORDER BY eligible.exact DESC, score, eligible.last_assigned_at NULLS FIRST, eligible.id
LIMIT 1`

// pickCandidate is the automatic distribution of rule 5: a lawyer who handles
// the area (or "outro"), with the fewest open opportunities, least recently
// assigned. Nil when the firm does not distribute automatically.
func pickCandidate(ctx context.Context, firmID int64, area models.PracticeArea) (*candidate, error) {
	rows, err := db.Select[candidate](ctx, candidateSQL, area, area, firmID, firmID)
	if err != nil || len(rows) == 0 {
		return nil, err
	}

	return &rows[0], nil
}

// CreateInitialOpportunity opens the intake card of a new lead in the first
// open stage, assigns a lawyer when the firm distributes automatically, and
// schedules the three follow-ups of rule 7. It runs in the intake transaction.
func CreateInitialOpportunity(ctx context.Context, firmID, contactID int64, requestedOn time.Time, actor *int64, area models.PracticeArea) error {
	pick, err := pickCandidate(ctx, firmID, area)
	if err != nil {
		return err
	}

	card, err := openCard(ctx, firmID, contactID, area, pick, actor)
	if err != nil {
		return err
	}

	if err := crmfollowups.ScheduleForIntake(ctx, firmID, card.ID, contactID, requestedOn, actor); err != nil {
		return err
	}

	return recordAutoAssignment(ctx, firmID, card.ID, actor, pick)
}

func openCard(ctx context.Context, firmID, contactID int64, area models.PracticeArea, pick *candidate, actor *int64) (models.Opportunity, error) {
	stageID, err := db.SelectOne[int64](ctx, "SELECT id FROM funnel_stages WHERE firm_id = ? AND kind = 'open' ORDER BY position LIMIT 1", firmID)
	if err != nil {
		return models.Opportunity{}, err
	}

	card := models.Opportunity{FirmID: firmID, ContactID: contactID, StageID: stageID, Title: IntakeTitle, PracticeArea: area}
	if pick != nil {
		card.ResponsibleMemberID = &pick.ID
	}

	return card, createCard(ctx, &card, actor)
}
