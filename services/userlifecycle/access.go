package userlifecycle

import (
	"context"

	"go.laravel.com/db"
)

// RevokeMemberAccess ends, at once, what a member could still do in a firm:
// user-started agent runs in flight, delegated connector tokens and pending
// break-glass requests. When no other active membership is left, the remember
// token and every web session of the user go too. Firm-owned background jobs
// keep running.
func RevokeMemberAccess(ctx context.Context, firmID, userID int64) error {
	statements := []string{
		`UPDATE agent_runs SET status = 'cancelled', error_code = 'member_revoked',
			finished_at = COALESCE(finished_at, now()), updated_at = now()
			WHERE firm_id = ? AND user_id = ? AND status IN ('queued', 'running', 'awaiting_plan_approval')`,
		`DELETE FROM connector_connections WHERE firm_id = ? AND user_id = ?`,
		`DELETE FROM connector_oauth_states WHERE firm_id = ? AND user_id = ?`,
		`UPDATE break_glass_requests SET status = 'revoked', updated_at = now()
			WHERE firm_id = ? AND requester_user_id = ? AND status IN ('pending', 'approved')`,
	}
	for _, statement := range statements {
		if _, err := db.Exec(ctx, statement, firmID, userID); err != nil {
			return err
		}
	}

	return endSessionsWithoutOtherFirm(ctx, userID)
}

func endSessionsWithoutOtherFirm(ctx context.Context, userID int64) error {
	others, err := db.Select[idRow](ctx, `SELECT id FROM firm_user WHERE user_id = ? AND active = true
		AND status = 'ativo' AND removed_at IS NULL LIMIT 1`, userID)
	if err != nil || len(others) > 0 {
		return err
	}
	if _, err := db.Exec(ctx, `UPDATE users SET remember_token = NULL, updated_at = now() WHERE id = ?`, userID); err != nil {
		return err
	}

	_, err = db.Exec(ctx, `DELETE FROM sessions WHERE user_id = ?`, userID)

	return err
}
