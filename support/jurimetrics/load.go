package jurimetrics

import (
	"context"
	"time"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

// factRow is a case with a recorded outcome, as the database returns it.
type factRow struct {
	ID          int64      `db:"id"`
	Area        *string    `db:"practice_area"`
	Court       *string    `db:"court"`
	District    *string    `db:"district"`
	Phase       *string    `db:"phase"`
	Responsible *int64     `db:"responsible_user_id"`
	Company     *bool      `db:"is_company"`
	Outcome     string     `db:"outcome"`
	OutcomeAt   time.Time  `db:"outcome_at"`
	OpenedOn    *time.Time `db:"opened_on"`
}

// LoadFacts reads every case with an outcome that the viewer may see, in the
// viewer's firm. The visibility rule runs in SQL, before anything is counted, so
// a sealed or confidential case the viewer cannot see changes no count.
func LoadFacts(ctx context.Context, viewer legalcase.Viewer) ([]Fact, error) {
	visible, args := viewer.VisibleCaseIDs(ctx)
	rows, err := db.Select[factRow](ctx, `SELECT c.id, c.practice_area, c.court, c.district, c.phase, c.responsible_user_id,
		contacts.is_company, c.outcome, c.outcome_at::timestamp AS outcome_at, c.opened_on::timestamp AS opened_on
		FROM legal_cases c LEFT JOIN contacts ON contacts.id = c.contact_id AND contacts.firm_id = c.firm_id
		WHERE c.firm_id = ? AND c.outcome IS NOT NULL AND c.outcome_at IS NOT NULL AND c.id IN (`+visible+`) ORDER BY c.id`,
		append([]any{viewer.FirmID}, args...)...)
	if err != nil {
		return nil, err
	}
	facts := make([]Fact, 0, len(rows))
	for _, row := range rows {
		facts = append(facts, factOf(row))
	}

	return facts, nil
}

func factOf(row factRow) Fact {
	fact := Fact{
		CaseID: row.ID, Area: row.Area, Court: row.Court, District: row.District, Phase: row.Phase, Responsible: row.Responsible,
		Outcome: row.Outcome, OutcomeAt: row.OutcomeAt, OpenedOn: row.OpenedOn,
	}
	if row.Company != nil {
		kind := "pf"
		if *row.Company {
			kind = "pj"
		}
		fact.ClientKind = &kind
	}

	return fact
}
