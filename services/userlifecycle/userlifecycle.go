// Package userlifecycle invites, accepts, revokes and reviews the members of a
// firm (ADM users, #27). Each change that must hold under concurrency runs in a
// transaction that first locks the firm row.
package userlifecycle

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"strings"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// Lifetimes, in days.
const (
	InviteTTLDays = 7
	DormantDays   = 90
)

// Statuses of firm_user.status that the models package does not name.
const statusInvited = "convidado"

// Messages shared by the invite flow.
const (
	msgStale = "O convite foi alterado em outra aba ou não está mais pendente. Atualize a página."
)

// MaskEmail hides all but the first letter of the local part.
func MaskEmail(email string) string {
	local, domain, found := strings.Cut(email, "@")
	if !found {
		return "***"
	}

	first := "*"
	if runes := []rune(local); len(runes) > 0 {
		first = string(runes[0])
	}

	return first + "***@" + domain
}

// HashInviteToken is the stored form of an invite token (hex SHA-256).
func HashInviteToken(raw string) string {
	sum := sha256.Sum256([]byte(raw))

	return hex.EncodeToString(sum[:])
}

// IsExistingAccount is true for a verified user or one with a membership that
// is not an open invitation: accepting must then prove the current password.
func IsExistingAccount(ctx context.Context, user models.User) (bool, error) {
	if user.EmailVerifiedAt != nil {
		return true, nil
	}

	rows, err := db.Select[idRow](ctx, `SELECT id FROM firm_user WHERE user_id = ? AND status <> ? LIMIT 1`,
		user.ID, statusInvited)

	return len(rows) > 0, err
}

type idRow struct {
	ID int64 `db:"id"`
}

// MemberError is a refusal on the `member` field.
func MemberError(message string) error { return httperr.Field("member", message) }
