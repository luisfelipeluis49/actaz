package portal

import (
	"context"

	"go.laravel.com/date"
	"go.laravel.com/db"
)

// RecordAudit appends an immutable row to portal_audit_logs.
func RecordAudit(ctx context.Context, firmID int64, contactID, legalCaseID, actorUserID *int64, action string, ip, userAgent *string, metadata any) error {
	ipEnc, uaEnc, err := encryptMeta(ctx, ip, userAgent)
	if err != nil {
		return err
	}
	if metadata == nil {
		metadata = map[string]any{}
	}
	_, err = db.Exec(ctx, `INSERT INTO portal_audit_logs
(firm_id, contact_id, legal_case_id, actor_user_id, action, ip_address_encrypted, user_agent_encrypted, metadata, created_at)
VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`,
		firmID, contactID, legalCaseID, actorUserID, action, ipEnc, uaEnc, metadata, date.Now(ctx).UTC())
	return err
}

func encryptMeta(ctx context.Context, ip, ua *string) (*string, *string, error) {
	ipEnc, err := encryptOptional(ctx, ip)
	if err != nil {
		return nil, nil, err
	}
	uaEnc, err := encryptOptional(ctx, ua)
	return ipEnc, uaEnc, err
}
