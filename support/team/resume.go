package team

import (
	"context"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

const resumeSQL = `UPDATE firm_user SET active = true, status = 'ativo', suspended_at = NULL,
		suspended_by_user_id = NULL, suspension_reason = NULL, revision = revision + 1, updated_at = ?
	WHERE id = ? AND firm_id = ? AND status = 'suspenso' AND removed_at IS NULL AND revision = ?`

// Resume reactivates a suspended member. It returns a refusal message when a
// rule stops it (removed, not suspended, stale revision), or an error.
func Resume(ctx context.Context, c Change) (string, error) {
	var refusal string

	err := db.Transaction(ctx, func(ctx context.Context) error {
		member, err := lockMember(ctx, c)
		if err != nil {
			return err
		}

		if refusal = resumeGuard(member); refusal != "" {
			return nil
		}

		refusal, err = refusalOf(db.Exec(ctx, resumeSQL, date.Now(ctx), member.ID, member.FirmID, c.Revision))

		return err
	})

	return refusal, err
}

// resumeGuard returns the rule the reactivation breaks, or "".
func resumeGuard(member models.FirmUser) string {
	switch {
	case member.Status == models.MemberRemoved || member.RemovedAt != nil:
		return MsgNoRevive
	case member.Status != models.MemberSuspended:
		return MsgNotPaused
	}

	return ""
}
