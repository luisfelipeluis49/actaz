// Package exportguard gates every CSV or data export: the permission to
// export, a per-user rate limit and an audit entry (LGPD art. 37).
package exportguard

import (
	"context"
	"net/http"
	"strings"

	"go.laravel.com/db"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Permission is the key that allows exporting firm data.
const Permission = "exportar.dados"

// MaxPerMinute is the exports one user may make in a minute.
const MaxPerMinute = 10

// RateLimited is the 429 message.
const RateLimited = "Limite de exportações por minuto atingido. Aguarde antes de exportar novamente."

// Authorize requires the export permission and a free slot in the minute.
func Authorize(ctx context.Context, firmID, userID int64) error {
	if !tenancy.Can(ctx, Permission) {
		return &web.Error{Status: http.StatusForbidden}
	}

	recent, err := db.SelectOne[int64](ctx, `SELECT COUNT(*) FROM export_logs
		WHERE firm_id = ? AND user_id = ? AND created_at > NOW() - INTERVAL '1 minute'`, firmID, userID)
	if err != nil || recent < MaxPerMinute {
		return err
	}

	return &web.Error{Status: http.StatusTooManyRequests, Message: RateLimited}
}

const claimSQL = `INSERT INTO export_logs (firm_id, user_id, export_kind, row_count, created_at)
	SELECT ?, ?, ?, ?, NOW()
	WHERE (SELECT COUNT(*) FROM export_logs
		WHERE firm_id = ? AND user_id = ? AND created_at > NOW() - INTERVAL '1 minute') < ?
	RETURNING id`

// Record claims the export slot under a per-user advisory lock, so two
// parallel exports cannot both pass the limit, and logs the export with its
// kind and row count (never its content).
func Record(ctx context.Context, firmID, userID int64, kind string, rows int) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		if _, err := db.Exec(ctx, "SELECT pg_advisory_xact_lock(?)", firmID*1_000_003^userID); err != nil {
			return err
		}

		ids, err := db.Select[int64](ctx, claimSQL, firmID, userID, kind, rows, firmID, userID, MaxPerMinute)
		if err != nil {
			return err
		}

		if len(ids) == 0 {
			return &web.Error{Status: http.StatusTooManyRequests, Message: RateLimited}
		}

		return audit(ctx, firmID, userID, kind, rows)
	})
}

func audit(ctx context.Context, firmID, userID int64, kind string, rows int) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &userID, Action: "data.exported", SubjectType: "export",
		Metadata: map[string]any{"export_kind": kind, "row_count": rows},
	})

	return err
}

// Cell quotes one CSV value and neutralizes a spreadsheet formula by
// prefixing a leading = + - @ tab or CR with an apostrophe.
func Cell(value string) string {
	if value != "" && strings.ContainsRune("=+-@\t\r", rune(value[0])) {
		value = "'" + value
	}

	return `"` + strings.ReplaceAll(value, `"`, `""`) + `"`
}
