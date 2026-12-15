package portal

import (
	"context"
	"database/sql"
	"errors"
	"strings"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// VerifyMagicToken verifies a magic-link token and returns the client and raw session token.
func VerifyMagicToken(ctx context.Context, firm models.Firm, rawToken string, ip, ua *string) (*models.Contact, string, error) {
	trimmed := strings.TrimSpace(rawToken)
	if trimmed == "" {
		return nil, "", nil
	}
	hash := Sha256Hex(trimmed)
	tok, err := model.Query[models.PortalLoginToken]().WhereEq("firm_id", firm.ID).WhereEq("magic_token_hash", hash).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, "", nil
	}
	if err != nil || !ConstTimeEq(tok.MagicTokenHash, hash) {
		return nil, "", err
	}
	if tok.ConsumedAt != nil || tok.ExpiresAt.Before(date.Now(ctx).UTC()) {
		return nil, "", nil
	}
	return completeLogin(ctx, firm, tok, ip, ua)
}

// VerifyOTPCode verifies an email + 6-digit OTP code and returns the client and raw session token.
func VerifyOTPCode(ctx context.Context, firm models.Firm, email, code string, ip, ua *string) (*models.Contact, string, error) {
	norm, trimmed := NormalizeEmail(email), strings.TrimSpace(code)
	if norm == "" || trimmed == "" {
		return nil, "", nil
	}
	tok, err := findActiveOTPToken(ctx, firm.ID, EmailHash(firm.ID, norm), date.Now(ctx).UTC())
	if err != nil || tok == nil {
		return nil, "", err
	}
	if !ConstTimeEq(tok.OtpCodeHash, Sha256Hex(trimmed)) {
		return nil, "", recordFailedOTP(ctx, firm.ID, *tok, ip, ua)
	}
	return completeLogin(ctx, firm, *tok, ip, ua)
}

func findActiveOTPToken(ctx context.Context, firmID int64, eHash string, now time.Time) (*models.PortalLoginToken, error) {
	tok, err := model.Query[models.PortalLoginToken]().
		WhereEq("firm_id", firmID).WhereEq("email_hash", eHash).WhereNull("consumed_at").
		OrderByDesc("id").First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil || tok.ExpiresAt.Before(now) || tok.AttemptCount >= MaxOTPAttempts {
		return nil, err
	}
	return &tok, nil
}

func recordFailedOTP(ctx context.Context, firmID int64, tok models.PortalLoginToken, ip, ua *string) error {
	now := date.Now(ctx).UTC()
	next, err := db.SelectOne[int32](ctx, `UPDATE portal_login_tokens
SET attempt_count = attempt_count + 1,
    consumed_at = CASE WHEN attempt_count + 1 >= ? THEN ? ELSE consumed_at END
WHERE id = ? AND firm_id = ? AND consumed_at IS NULL
RETURNING attempt_count`, MaxOTPAttempts, now, tok.ID, firmID)
	if err != nil && !errors.Is(err, sql.ErrNoRows) {
		return err
	}
	return RecordAudit(ctx, firmID, &tok.ContactID, nil, nil, "portal.login.failed_otp", ip, ua, map[string]any{"attempts": next})
}

func completeLogin(ctx context.Context, firm models.Firm, tok models.PortalLoginToken, ip, ua *string) (*models.Contact, string, error) {
	contact, acc, err := loadLoginSubject(ctx, firm.ID, tok.ContactID)
	if err != nil || contact == nil {
		return nil, "", err
	}
	now := date.Now(ctx).UTC()
	if ok, err := consumeLoginToken(ctx, firm.ID, tok.ID, now); err != nil || !ok {
		return nil, "", err
	}
	if err := activateAccess(ctx, acc, now); err != nil {
		return nil, "", err
	}
	rawSession, err := createPortalSession(ctx, firm.ID, contact.ID, ip, ua, now)
	if err != nil {
		return nil, "", err
	}
	return contact, rawSession, RecordAudit(ctx, firm.ID, &contact.ID, nil, nil, "portal.login.succeeded", ip, ua, nil)
}

func consumeLoginToken(ctx context.Context, firmID, tokenID int64, now time.Time) (bool, error) {
	res, err := db.Exec(ctx, `UPDATE portal_login_tokens SET consumed_at = ?
WHERE id = ? AND firm_id = ? AND consumed_at IS NULL`, now, tokenID, firmID)
	if err != nil {
		return false, err
	}
	affected, err := res.RowsAffected()
	return affected > 0, err
}

func loadLoginSubject(ctx context.Context, firmID, contactID int64) (*models.Contact, *models.PortalAccess, error) {
	contact, err := model.Query[models.Contact]().
		WhereEq("firm_id", firmID).WhereEq("id", contactID).WhereNull("anonymized_at").First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil, nil
	}
	if err != nil {
		return nil, nil, err
	}
	acc, err := FindAccess(ctx, firmID, contact.ID)
	if err != nil || acc == nil || !acc.IsLoginAllowed() {
		return nil, nil, err
	}
	return &contact, acc, nil
}

func activateAccess(ctx context.Context, acc *models.PortalAccess, now time.Time) error {
	activated := acc.ActivatedAt
	if activated == nil {
		activated = &now
	}
	privacyAck := acc.PrivacyAcknowledgedAt
	if privacyAck == nil {
		privacyAck = &now
	}
	return model.Update(ctx, acc, db.Values{
		"status": "ativo", "activated_at": activated, "privacy_acknowledged_at": privacyAck, "last_login_at": now,
	})
}

func createPortalSession(ctx context.Context, firmID, contactID int64, ip, ua *string, now time.Time) (string, error) {
	raw, err := GenerateToken()
	if err != nil {
		return "", err
	}
	ipEnc, err := encryptOptional(ctx, ip)
	if err != nil {
		return "", err
	}
	uaEnc, err := encryptOptional(ctx, ua)
	if err != nil {
		return "", err
	}
	_, err = db.Exec(ctx, `INSERT INTO portal_sessions
(firm_id, contact_id, token_hash, ip_address_encrypted, user_agent_encrypted, last_activity_at, expires_at, created_at, updated_at)
VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`,
		firmID, contactID, Sha256Hex(raw), ipEnc, uaEnc, now, now.Add(SessionMax), now, now)
	return raw, err
}
