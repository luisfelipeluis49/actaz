package team

import (
	"context"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

const suspendSQL = `UPDATE firm_user SET active = false, status = 'suspenso', suspended_at = ?,
		suspended_by_user_id = ?, suspension_reason = ?, revision = revision + 1, updated_at = ?
	WHERE id = ? AND firm_id = ? AND status = 'ativo' AND removed_at IS NULL AND revision = ?`

// Suspend suspends a member. It returns a refusal message when a rule stops it
// (removed, self, not active, last manager, stale revision), or an error.
func Suspend(ctx context.Context, c Change) (string, error) {
	var refusal string

	err := db.Transaction(ctx, func(ctx context.Context) error {
		member, err := lockMember(ctx, c)
		if err != nil {
			return err
		}

		if refusal, err = suspendGuard(ctx, c, member); err != nil || refusal != "" {
			return err
		}

		refusal, err = suspendRow(ctx, c, member)

		return err
	})

	return refusal, err
}

// suspendRow writes the suspension, checking the revision the caller saw.
func suspendRow(ctx context.Context, c Change, member models.FirmUser) (string, error) {
	now := date.Now(ctx)

	return refusalOf(db.Exec(ctx, suspendSQL, now, c.ActorUserID, c.Reason, now,
		member.ID, member.FirmID, c.Revision))
}

// suspendGuard returns the rule the suspension breaks, or "".
func suspendGuard(ctx context.Context, c Change, member models.FirmUser) (string, error) {
	switch {
	case member.RemovedAt != nil || member.Status == models.MemberRemoved:
		return MsgRemoved, nil
	case member.UserID == c.ActorUserID:
		return MsgSelf, nil
	case member.Status != models.MemberActive:
		return MsgNotActive, nil
	}

	other, err := hasOtherManager(ctx, member)
	if err != nil || other {
		return "", err
	}

	return MsgLastAdmin, nil
}
