package agenda

import (
	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	support "github.com/luisfelipeluis49/actaz/support/agenda"
)

// lists are the picker options the page offers next to the board.
type lists struct {
	members []support.MemberOption
	cases   []support.CaseOption
}

// newScope resolves what the viewer may see: the active members, the visible
// cases (all of them name their cards; closed ones are not offered for new
// links) and the filters that apply. Without `law.cases.view` no case is read.
func newScope(r *web.Request, f Filters, routeArea models.Area) (support.Scope, lists, error) {
	viewer, err := support.RequireViewer(r)
	if err != nil {
		return support.Scope{}, lists{}, auth.Deny("Seu usuário não pertence a este escritório.")
	}
	members, err := support.Members(r, viewer.FirmID)
	if err != nil {
		return support.Scope{}, lists{}, err
	}
	all, err := visibleCases(r, viewer)
	if err != nil {
		return support.Scope{}, lists{}, err
	}
	scope := filteredScope(viewer, f, routeArea)
	nameThings(&scope, members, all)

	return scope, lists{members: members, cases: offered(all)}, nil
}

// visibleCases lists the cases only for a member who may view cases.
func visibleCases(r *web.Request, viewer support.Viewer) ([]support.CaseOption, error) {
	if !viewer.CanViewCases {
		return []support.CaseOption{}, nil
	}

	return viewer.VisibleCases(r)
}

// filteredScope applies the filters: the area (`all` means every area) and the
// case, which only a member who may view cases can filter by.
func filteredScope(viewer support.Viewer, f Filters, routeArea models.Area) support.Scope {
	scope := support.Scope{
		Viewer: viewer, AssigneeID: f.assigneeID(viewer.UserID), MemberNames: map[int64]string{}, CaseTitles: map[int64]string{},
	}
	if area := f.areaOr(routeArea); area != areaAll {
		scope.Area = models.Area(area)
	}
	if viewer.CanViewCases {
		scope.LegalCaseID = f.LegalCaseID
	}

	return scope
}

// offered drops closed and archived cases from the link picker.
func offered(all []support.CaseOption) []support.CaseOption {
	options := []support.CaseOption{}
	for _, c := range all {
		if !support.IsClosed(c.Status) {
			options = append(options, c)
		}
	}

	return options
}

// nameThings fills the lookups that title the cards: every visible case, even
// a closed one, and every active member.
func nameThings(scope *support.Scope, members []support.MemberOption, cases []support.CaseOption) {
	for _, m := range members {
		scope.MemberNames[m.ID] = m.Name
	}
	for _, c := range cases {
		scope.CaseTitles[c.ID] = c.Title
	}
}
