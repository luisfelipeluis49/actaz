package deadlines

import (
	"context"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

// firmCases are the cases the member may see (a sealed case only for its
// allow-list, #28), by title, with the court their number names.
func firmCases(ctx context.Context) ([]pages.DeadlineCase, error) {
	viewer, err := legalcase.RequireViewer(ctx)
	if err != nil {
		return nil, err
	}
	visible, err := viewer.VisibleCases(ctx)
	if err != nil {
		return nil, err
	}
	options := make([]pages.DeadlineCase, 0, len(visible))
	for _, c := range visible {
		options = append(options, pages.DeadlineCase{ID: c.ID, Title: c.Title, CaseNumber: c.CaseNumber, CourtRef: courtOf(c.CaseNumber), Status: c.Status})
	}

	return options, nil
}

// courtOf is the J.TR code of a CNJ number, nil when it names no court.
func courtOf(number *string) *string {
	if number == nil {
		return nil
	}
	ref, ok := courtref.Parse(*number)
	if !ok {
		return nil
	}
	code, ok := ref.Code()
	if !ok {
		return nil
	}

	return &code
}

// openCases are the cases that still accept a deadline in the form (#23).
func openCases(all []pages.DeadlineCase) []pages.DeadlineCase {
	open := make([]pages.DeadlineCase, 0, len(all))
	for _, c := range all {
		if !legalcase.IsClosed(c.Status) {
			open = append(open, c)
		}
	}

	return open
}
