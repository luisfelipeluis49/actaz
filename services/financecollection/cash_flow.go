// Package financecollection computes cash-flow projections and collection summaries.
package financecollection

import (
	"context"
	"sort"
	"strconv"

	"go.laravel.com/date"
	"go.laravel.com/db"
)

// CashFlowRow is one period/bucket row of the cash flow report.
type CashFlowRow struct {
	Period            string `json:"period"`
	Bucket            string `json:"bucket"`
	RealizedInCents   string `json:"realized_in_cents"`
	RealizedOutCents  string `json:"realized_out_cents"`
	ProjectedInCents  string `json:"projected_in_cents"`
	ProjectedOutCents string `json:"projected_out_cents"`
}

type flowTitle struct {
	AmountCents int64  `db:"amount_cents"`
	PaidCents   int64  `db:"paid_cents"`
	Kind        string `db:"kind"`
	DueOn       string `db:"due_on"`
	Status      string `db:"status"`
}

type flowTotals struct {
	projectedIn  int64
	projectedOut int64
}

// CashFlow returns projected and realized cash-flow rows for a date range.
func CashFlow(ctx context.Context, firmID int64, from, until, grouping string, accountID *int64) ([]CashFlowRow, error) {
	titles, err := loadFlowTitles(ctx, firmID, from, until, accountID)
	if err != nil {
		return nil, err
	}
	grouped := groupProjectedTitles(titles, grouping)

	return buildFlowRows(grouped), nil
}

func loadFlowTitles(ctx context.Context, firmID int64, from, until string, accountID *int64) ([]flowTitle, error) {
	return db.Select[flowTitle](ctx, `SELECT t.amount_cents,
		COALESCE(sum(s.principal_cents) FILTER (WHERE s.reversed_by_entry_id IS NULL), 0)::bigint AS paid_cents,
		t.kind, t.due_on::text AS due_on, t.status
		FROM finance_titles t JOIN finance_categories c ON c.firm_id = t.firm_id AND c.id = t.category_id
		LEFT JOIN finance_title_settlements s ON s.firm_id = t.firm_id AND s.title_id = t.id
		WHERE t.firm_id = ? AND t.due_on BETWEEN ?::date AND ?::date
		  AND (?::bigint IS NULL OR t.default_account_id = ?)
		  AND c.nature NOT IN ('transferencia','passivo_terceiros')
		GROUP BY t.id, c.nature, c.code ORDER BY t.due_on, t.id`, firmID, from, until, accountID, accountID)
}

func groupProjectedTitles(titles []flowTitle, grouping string) map[string]*flowTotals {
	grouped := map[string]*flowTotals{}
	for _, t := range titles {
		if t.Status != "aberto" && t.Status != "parcial" {
			continue
		}
		addProjected(getOrInitSlot(grouped, periodKey(t.DueOn, grouping)), t)
	}

	return grouped
}

func addProjected(slot *flowTotals, t flowTitle) {
	outstanding := t.AmountCents - t.PaidCents
	if outstanding <= 0 {
		return
	}
	if t.Kind == "receber" {
		slot.projectedIn += outstanding
	} else {
		slot.projectedOut += outstanding
	}
}

func getOrInitSlot(m map[string]*flowTotals, key string) *flowTotals {
	if s, ok := m[key]; ok {
		return s
	}
	s := &flowTotals{}
	m[key] = s

	return s
}

func periodKey(dueOn, grouping string) string {
	d, err := date.Parse(dueOn)
	if err != nil {
		return dueOn
	}
	if grouping == "month" {
		return d.Format("2006-01")
	}

	return d.String()
}

func buildFlowRows(grouped map[string]*flowTotals) []CashFlowRow {
	keys := make([]string, 0, len(grouped))
	for k := range grouped {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	out := make([]CashFlowRow, 0, len(keys))
	for _, k := range keys {
		t := grouped[k]
		out = append(out, CashFlowRow{
			Period: k, Bucket: "Previsto",
			RealizedInCents: "0", RealizedOutCents: "0",
			ProjectedInCents:  strconv.FormatInt(t.projectedIn, 10),
			ProjectedOutCents: strconv.FormatInt(t.projectedOut, 10),
		})
	}

	return out
}
