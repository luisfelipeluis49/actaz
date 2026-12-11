package agenda

import (
	"context"

	"go.laravel.com/db"
)

// MemberOption is an active member of the firm, for the assignee pickers.
type MemberOption struct {
	ID   int64  `json:"id" db:"id"`
	Name string `json:"name" db:"name"`
}

// Scope is what the current request may see; the board and the merged items
// share it. Every query it builds is already limited to the viewer's firm.
type Scope struct {
	Viewer      Viewer
	Area        string
	AssigneeID  *int64
	LegalCaseID *int64
	MemberNames map[int64]string
	CaseTitles  map[int64]string
}

// Members lists the firm's active members by name.
func Members(ctx context.Context, firmID int64) ([]MemberOption, error) {
	members, err := db.Select[MemberOption](ctx, `SELECT users.id, users.name FROM users
		JOIN firm_user ON firm_user.user_id = users.id
		WHERE firm_user.firm_id = ? AND firm_user.active = true ORDER BY users.name, users.id`, firmID)
	if members == nil {
		members = []MemberOption{}
	}

	return members, err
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
