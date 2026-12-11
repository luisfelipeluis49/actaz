package agenda

import (
	"context"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/team"
)

// Scope is what the current request may see; the board and the merged items
// share it. Every query it builds is already limited to the viewer's firm.
type Scope struct {
	Viewer      Viewer
	Area        models.Area
	AssigneeID  *int64
	LegalCaseID *int64
	MemberNames map[int64]string
	CaseTitles  map[int64]string
}

// MemberOption is an active member of the firm, for the assignee pickers.
type MemberOption = team.MemberOption

// Members lists the firm's active members by name.
func Members(ctx context.Context, firmID int64) ([]MemberOption, error) {
	return team.Members(ctx, firmID)
}

// IsActiveMember reports whether the user is an active member of the firm.
func IsActiveMember(ctx context.Context, firmID, userID int64) (bool, error) {
	return team.IsActiveMember(ctx, firmID, userID)
}

// MemberName is the name of a member, or nil for an unknown or empty ID.
func (s Scope) MemberName(id *int64) *string { return lookup(s.MemberNames, id) }

// CaseTitle is the title of a visible case, or nil.
func (s Scope) CaseTitle(id *int64) *string { return lookup(s.CaseTitles, id) }

func lookup(names map[int64]string, id *int64) *string {
	if id == nil {
		return nil
	}
	name, ok := names[*id]
	if !ok {
		return nil
	}

	return &name
}

// OptionalCaseClause limits an optional case link: unlinked rows, plus linked
// ones when the viewer may view cases and the case is visible to them.
func (s Scope) OptionalCaseClause(ctx context.Context, column string) (string, []any) {
	if !s.Viewer.CanViewCases {
		return column + " IS NULL", nil
	}
	sql, args := s.Viewer.VisibleCaseIDs(ctx)

	return column + " IS NULL OR " + column + " IN (" + sql + ")", args
}

// RequiredCaseClause limits a row that always has a case.
func (s Scope) RequiredCaseClause(ctx context.Context, column string) (string, []any) {
	sql, args := s.Viewer.VisibleCaseIDs(ctx)

	return column + " IN (" + sql + ")", args
}
