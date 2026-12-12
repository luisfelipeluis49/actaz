package models

import (
	"context"
	"time"

	"go.laravel.com/db"
)

// OAB registration kinds (Lei 8.906/1994, Art. 10 caput and §2º).
const (
	OABPrincipal     = "principal"
	OABSupplementary = "supplementary"
)

// MemberOABRegistration is a firm member's OAB registration. The publication
// matcher keys on (number, state), because OAB numbers are only unique within a
// section.
type MemberOABRegistration struct {
	ID        int64     `json:"id"`
	FirmID    int64     `json:"firm_id"`
	UserID    int64     `json:"user_id"`
	Number    string    `json:"number"`
	State     string    `json:"state"`
	Kind      string    `json:"kind"`
	Active    bool      `json:"active" db:",default"`
	CreatedAt time.Time `json:"created_at"`
	UpdatedAt time.Time `json:"updated_at"`
}

// TableName is the table's real name.
func (MemberOABRegistration) TableName() string { return "member_oab_registrations" }

// ActiveOABPairs are the active registrations of active members of the firm:
// the pairs the matcher and the DJEN queries use, oldest first.
func ActiveOABPairs(ctx context.Context, firmID int64) ([]MemberOABRegistration, error) {
	return db.Select[MemberOABRegistration](ctx, `SELECT r.* FROM member_oab_registrations r
		JOIN firm_user ON firm_user.user_id = r.user_id AND firm_user.firm_id = r.firm_id
		WHERE r.firm_id = ? AND r.active = true AND `+activeMembership+` ORDER BY r.id`, firmID)
}

// activeMembership mirrors team.ActiveMembership (models cannot import it).
const activeMembership = "firm_user.active = true AND firm_user.status = 'ativo' AND firm_user.removed_at IS NULL"
