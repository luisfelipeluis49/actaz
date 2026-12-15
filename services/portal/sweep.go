package portal

import (
	"context"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmretention"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// NotifyDocumentRequest emails the client about a newly requested portal document.
func NotifyDocumentRequest(ctx context.Context, firm models.Firm, contact models.Contact, req *models.DocumentRequirement, portalURL string, mailer Mailer) error {
	if contact.Email == nil || NormalizeEmail(*contact.Email) == "" {
		return nil
	}
	acc, err := FindAccess(ctx, firm.ID, contact.ID)
	if err != nil || acc == nil || !acc.IsLoginAllowed() {
		return err
	}
	return sendDocReqMail(ctx, firm, contact, req, portalURL, mailer)
}

func sendDocReqMail(ctx context.Context, firm models.Firm, contact models.Contact, req *models.DocumentRequirement, portalURL string, mailer Mailer) error {
	label, err := decryptString(ctx, req.LabelEncrypted)
	if err != nil {
		return err
	}
	msg := DocumentRequestMail{
		To: NormalizeEmail(*contact.Email), FirmName: firm.Name, ContactName: contact.Name,
		DocumentLabel: label, PortalURL: portalURL,
	}
	if err := mailer.SendDocumentRequest(ctx, msg); err != nil {
		return err
	}
	return model.Update(ctx, req, db.Values{"portal_notified_at": date.Now(ctx).UTC()})
}

// SweepExpired deletes stale login tokens, expired sessions, and 5-year-old audit logs.
func SweepExpired(ctx context.Context) (int64, int64, int64, error) {
	cutoff := date.Now(ctx).UTC().Add(-24 * time.Hour)
	tokens, err := execCount(ctx, `DELETE FROM portal_login_tokens
WHERE expires_at < ? OR (consumed_at IS NOT NULL AND consumed_at < ?)`, cutoff, cutoff)
	if err != nil {
		return 0, 0, 0, err
	}
	sessions, err := execCount(ctx, `DELETE FROM portal_sessions
WHERE expires_at < ? OR (revoked_at IS NOT NULL AND revoked_at < ?)`, cutoff, cutoff)
	if err != nil {
		return 0, 0, 0, err
	}
	audits, err := sweepOldAudits(ctx)
	return tokens, sessions, audits, err
}

func sweepOldAudits(ctx context.Context) (int64, error) {
	today := date.Of(date.Now(ctx).In(zone.Location))
	auditCutoff := crmretention.AddYearsCC132(today, -5)
	var deleted int64
	err := db.Transaction(ctx, func(ctx context.Context) error {
		var txErr error
		deleted, txErr = deleteOldAuditsInTx(ctx, auditCutoff)
		return txErr
	})
	return deleted, err
}

func deleteOldAuditsInTx(ctx context.Context, auditCutoff date.Date) (int64, error) {
	prev, err := db.SelectOne[string](ctx, "SELECT COALESCE(current_setting('actaz.crm_erasure', true), '')")
	if err != nil {
		return 0, err
	}
	if _, err := db.Exec(ctx, "SELECT set_config('actaz.crm_erasure', 'on', true)"); err != nil {
		return 0, err
	}
	deleted, err := execCount(ctx, `DELETE FROM portal_audit_logs
WHERE (created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date < ?`, auditCutoff)
	if err != nil {
		return 0, err
	}
	_, err = db.Exec(ctx, "SELECT set_config('actaz.crm_erasure', ?, true)", prev)
	return deleted, err
}

func execCount(ctx context.Context, query string, args ...any) (int64, error) {
	res, err := db.Exec(ctx, query, args...)
	if err != nil {
		return 0, err
	}
	return res.RowsAffected()
}
