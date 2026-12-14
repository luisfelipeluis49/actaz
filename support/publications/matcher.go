package publications

import (
	"context"
	"sort"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/cnj"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

// queriedCaseStatuses are the case statuses whose CNJ numbers are queried.
var queriedCaseStatuses = []string{"active", "suspended"}

type oabKey struct{ number, state string }

// matcher holds a firm's matching keys: the CNJ numbers of its cases, then its
// active members' (OAB number, state) pairs.
type matcher struct {
	firmID  int64
	cases   []string // CNJ digits of cases whose numbers are queried, sorted
	pairs   map[oabKey]int64
	ordered []oabKey
}

func loadMatcher(ctx context.Context, firmID int64) (*matcher, error) {
	numbers, err := queriedCaseNumbers(ctx, firmID)
	if err != nil {
		return nil, err
	}
	registrations, err := models.ActiveOABPairs(ctx, firmID)
	if err != nil {
		return nil, err
	}
	m := &matcher{firmID: firmID, cases: numbers, pairs: map[oabKey]int64{}}
	for _, r := range registrations {
		key := oabKey{r.Number, r.State}
		if _, seen := m.pairs[key]; !seen {
			m.ordered = append(m.ordered, key)
		}
		m.pairs[key] = r.UserID
	}

	return m, nil
}

// queriedCaseNumbers are the CNJ digits of the firm's active and suspended
// cases. Sealed cases' numbers are read through their text: the plain column is
// null.
func queriedCaseNumbers(ctx context.Context, firmID int64) ([]string, error) {
	rows, err := model.Query[models.LegalCase]().WhereEq("firm_id", firmID).WhereIn("status", queriedCaseStatuses).
		WhereRaw("(case_number IS NOT NULL OR is_sealed = true)").OrderBy("id").Get(ctx)
	if err != nil {
		return nil, err
	}
	seen := map[string]bool{}
	var digits []string
	for i := range rows {
		if d := caseDigits(&rows[i]); d != "" && !seen[d] {
			seen[d] = true
			digits = append(digits, d)
		}
	}
	sort.Strings(digits)

	return digits, nil
}

// caseDigits are the 20 CNJ digits of the case, or "" when it has none.
func caseDigits(c *models.LegalCase) string {
	number := legalcase.TextOf(c).CaseNumber
	if number == nil {
		return ""
	}
	if d := onlyDigits(*number); len(d) == 20 {
		return d
	}

	return ""
}

func onlyDigits(s string) string { return Raw{CaseNumber: &s}.CaseDigits() }

// queries are one per OAB pair, then (on catch-up days) one per case number.
func (m *matcher) queries(plan Plan) []Query {
	out := make([]Query, 0, len(m.ordered)+len(m.cases))
	for _, k := range m.ordered {
		out = append(out, Query{Number: k.number, State: k.state, From: plan.From, To: plan.To})
	}
	if plan.CaseFrom == nil {
		return out
	}
	for _, digits := range m.cases {
		out = append(out, Query{Digits: digits, From: *plan.CaseFrom, To: plan.To})
	}

	return out
}

// match is the case the CNJ number found, or the member whose OAB pair is a
// recipient.
type match struct{ caseID, userID *int64 }

// find tries the CNJ number first, then the OAB pairs (spike 0007, steps 1, 2).
func (m *matcher) find(ctx context.Context, item Raw) (*match, error) {
	caseID, err := m.caseFor(ctx, item)
	if err != nil {
		return nil, err
	}
	if caseID != nil {
		return &match{caseID: caseID}, nil
	}
	if user := m.suggestedUser(item); user != nil {
		return &match{userID: user}, nil
	}

	return nil, nil //nolint:nilnil // no match is a normal outcome
}

// caseFor is the firm's case with the item's CNJ number, sealed ones included.
// It is system-level, with no user: matching must still link a sealed case's
// publications; who may see them is decided by the inbox's visible cases. Sealed
// cases store no plain number, so it matches through the blind index.
func (m *matcher) caseFor(ctx context.Context, item Raw) (*int64, error) {
	if item.CaseNumber == nil {
		return nil, nil
	}
	number, err := cnj.Parse(*item.CaseNumber)
	if err != nil {
		return nil, nil //nolint:nilerr // an unparsable number matches no case
	}
	index, err := legalcase.CNJIndex(ctx, m.firmID, item.CaseNumber)
	if err != nil {
		return nil, err
	}
	found, err := model.Query[models.LegalCase]().WhereEq("firm_id", m.firmID).
		WhereRaw("(case_number_index = ? OR case_number = ?)", *index, number.String()).OrderBy("id").Limit(1).Get(ctx)
	if err != nil || len(found) == 0 {
		return nil, err
	}

	return &found[0].ID, nil
}

func (m *matcher) suggestedUser(item Raw) *int64 {
	for _, lawyer := range item.Lawyers {
		if user, ok := m.pairs[oabKey{lawyer.Number, lawyer.State}]; ok && lawyer.Number != "" && lawyer.State != "" {
			return &user
		}
	}

	return nil
}
