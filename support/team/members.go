package team

import (
	"context"

	"go.laravel.com/db"
)

// ActiveMembership is the one definition of an active member of a firm, for
// every query on firm_user that offers or checks a person: the flag, the status
// and not removed. It matches tenancy.Resolve (a suspended or removed member is
// not offered as an assignee or holder and is refused as one).
// ActiveMembership is the SQL condition of an active firm_user row.
const ActiveMembership = "firm_user.active = true AND firm_user.status = 'ativo' AND firm_user.removed_at IS NULL"

// MemberOption is an active member of the firm, for pickers.
type MemberOption struct {
	ID   int64  `json:"id" db:"id"`
	Name string `json:"name" db:"name"`
}

// Members lists the firm's active members by name.
func Members(ctx context.Context, firmID int64) ([]MemberOption, error) {
	members, err := db.Select[MemberOption](ctx, `SELECT users.id, users.name FROM users
		JOIN firm_user ON firm_user.user_id = users.id
		WHERE firm_user.firm_id = ? AND `+ActiveMembership+` ORDER BY users.name, users.id`, firmID)
	if members == nil {
		members = []MemberOption{}
	}

	return members, err
}

type memberID struct {
	ID int64 `db:"id"`
}

// IsActiveMember reports whether the user is an active member of the firm.
func IsActiveMember(ctx context.Context, firmID, userID int64) (bool, error) {
	rows, err := db.Select[memberID](ctx, `SELECT firm_user.id FROM firm_user
		WHERE firm_user.firm_id = ? AND firm_user.user_id = ? AND `+ActiveMembership+` LIMIT 1`, firmID, userID)

	return len(rows) > 0, err
}
