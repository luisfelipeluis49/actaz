package portal

import (
	"context"
	"strings"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// RequestLogin issues a magic link and 6-digit OTP if the email belongs to an
// eligible portal contact. Never reveals whether the email exists.
func RequestLogin(ctx context.Context, firm models.Firm, email, origin string, ip, ua *string, mailer Mailer) error {
	norm := NormalizeEmail(email)
	if norm == "" {
		return nil
	}
	contact, err := findEligibleContact(ctx, firm.ID, norm)
	if err != nil || contact == nil {
		return err
	}
	now := date.Now(ctx).UTC()
	if limited, err := isLoginThrottled(ctx, firm.ID, contact.ID, now); err != nil || limited {
		return err
	}
	return issueLoginToken(ctx, firm, *contact, norm, origin, ip, ua, now, mailer)
}

func findEligibleContact(ctx context.Context, firmID int64, normEmail string) (*models.Contact, error) {
	contacts, err := model.Query[models.Contact]().
		WhereEq("firm_id", firmID).WhereNull("anonymized_at").WhereNotNull("email").Get(ctx)
	if err != nil {
		return nil, err
	}
	for i := range contacts {
		c := &contacts[i]
		if c.Email == nil || NormalizeEmail(*c.Email) != normEmail {
			continue
		}
		acc, err := FindAccess(ctx, firmID, c.ID)
		if err != nil || acc == nil || !acc.IsLoginAllowed() {
			return nil, err
		}
		return c, nil
	}
	return nil, nil
}

func isLoginThrottled(ctx context.Context, firmID, contactID int64, now time.Time) (bool, error) {
	recent, err := db.SelectOne[int64](ctx, `SELECT count(*) FROM portal_login_tokens
WHERE firm_id = ? AND contact_id = ? AND created_at >= ?`, firmID, contactID, now.Add(-LoginCooldown))
	if err != nil || recent > 0 {
		return recent > 0, err
	}
	hourly, err := db.SelectOne[int64](ctx, `SELECT count(*) FROM portal_login_tokens
WHERE firm_id = ? AND contact_id = ? AND created_at >= ?`, firmID, contactID, now.Add(-time.Hour))
	return hourly >= MaxLoginPerHour, err
}

func issueLoginToken(ctx context.Context, firm models.Firm, contact models.Contact, normEmail, origin string, ip, ua *string, now time.Time, mailer Mailer) error {
	rawMagic, rawOTP, err := generateChallenge()
	if err != nil {
		return err
	}
	if err := storeLoginToken(ctx, firm.ID, contact.ID, normEmail, rawMagic, rawOTP, now); err != nil {
		return err
	}
	magicURL := strings.TrimRight(origin, "/") + "/portal/magic?token=" + rawMagic
	msg := LoginCodeMail{
		To: normEmail, FirmName: firm.Name, ContactName: contact.Name,
		MagicURL: magicURL, OTPCode: rawOTP, TTLMinutes: int64(TokenTTL / time.Minute),
	}
	if err := mailer.SendLoginCode(ctx, msg); err != nil {
		return err
	}
	return RecordAudit(ctx, firm.ID, &contact.ID, nil, nil, "portal.login.requested", ip, ua, nil)
}

func generateChallenge() (string, string, error) {
	magic, err := GenerateToken()
	if err != nil {
		return "", "", err
	}
	otp, err := GenerateOTPCode()
	return magic, otp, err
}

func storeLoginToken(ctx context.Context, firmID, contactID int64, normEmail, rawMagic, rawOTP string, now time.Time) error {
	if _, err := db.Exec(ctx, `UPDATE portal_login_tokens SET consumed_at = ?
WHERE firm_id = ? AND contact_id = ? AND consumed_at IS NULL`, now, firmID, contactID); err != nil {
		return err
	}
	_, err := db.Exec(ctx, `INSERT INTO portal_login_tokens
(firm_id, contact_id, email_hash, magic_token_hash, otp_code_hash, attempt_count, expires_at, created_at)
VALUES (?, ?, ?, ?, ?, 0, ?, ?)`,
		firmID, contactID, EmailHash(firmID, normEmail), Sha256Hex(rawMagic), Sha256Hex(rawOTP), now.Add(TokenTTL), now)
	return err
}
