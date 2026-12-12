package courtevents

import (
	"context"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/team"
)

// labels name the rows: case titles and numbers, and member names.
type labels struct {
	cases   map[int64]legalcase.CaseOption
	names   map[int64]string
	members []team.MemberOption
}

// labelsFor reads the firm's active members and indexes the cases the member
// may see (a sealed case shows its decrypted title only to its allow-list).
func labelsFor(ctx context.Context, firmID int64, cases []legalcase.CaseOption) (labels, error) {
	members, err := team.Members(ctx, firmID)
	l := labels{cases: make(map[int64]legalcase.CaseOption, len(cases)), names: make(map[int64]string, len(members)), members: members}
	for _, c := range cases {
		l.cases[c.ID] = c
	}
	for _, m := range members {
		l.names[m.ID] = m.Name
	}

	return l, err
}

func (l labels) caseOf(id int64) (title, number *string) {
	c, ok := l.cases[id]
	if !ok {
		return nil, nil
	}

	return &c.Title, c.CaseNumber
}

func (l labels) member(id *int64) *string {
	if id == nil {
		return nil
	}
	name, ok := l.names[*id]
	if !ok {
		return nil
	}

	return &name
}

// caseOptions are the cases that still accept a hearing or an examination.
func caseOptions(cases []legalcase.CaseOption) []pages.CourtCaseOption {
	options := make([]pages.CourtCaseOption, 0, len(cases))
	for _, c := range cases {
		if !legalcase.IsClosed(c.Status) {
			options = append(options, pages.CourtCaseOption{ID: c.ID, Title: c.Title, CaseNumber: c.CaseNumber})
		}
	}

	return options
}
