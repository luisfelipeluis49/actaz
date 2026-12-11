package tenancy

import (
	"context"
	"log/slog"
	"time"

	"go.laravel.com/db"
)

// accessWindow is how often a request refreshes last_accessed_at.
const accessWindow = 15 * time.Minute

// AccessDue reports whether last_accessed_at is old enough to refresh: never
// set, or at least a window old, in either direction of clock skew.
func AccessDue(last *time.Time, now time.Time) bool {
	return last == nil || now.Sub(*last).Abs() >= accessWindow
}

// RecordAccess stamps the membership's last_accessed_at. A failed write must
// not fail the request, but it is logged with the membership so it is seen.
func RecordAccess(ctx context.Context, membershipID int64, now time.Time) {
	_, err := db.Exec(ctx, `UPDATE firm_user SET last_accessed_at = ? WHERE id = ? AND status = 'ativo'`,
		now, membershipID)
	if err != nil {
		slog.ErrorContext(ctx, "could not record the membership access",
			"membership_id", membershipID, "error", err.Error())
	}
}
