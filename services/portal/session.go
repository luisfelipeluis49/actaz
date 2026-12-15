package portal

import (
	"context"
	"database/sql"
	"errors"
	"strings"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// AuthenticateSession validates a raw session cookie for firm and slides last_activity_at.
func AuthenticateSession(ctx context.Context, firm models.Firm, rawToken string) (*AuthenticatedClient, error) {
	sess, err := findValidSession(ctx, firm.ID, rawToken)
	if err != nil || sess == nil {
		return nil, err
	}
	contact, acc, err := loadLoginSubject(ctx, firm.ID, sess.ContactID)
	if err != nil || contact == nil {
		return nil, err
	}
	if err := model.Update(ctx, sess, db.Values{"last_activity_at": date.Now(ctx).UTC()}); err != nil {
		return nil, err
	}
	return &AuthenticatedClient{Firm: firm, Contact: *contact, Access: *acc, Session: *sess}, nil
}

func findValidSession(ctx context.Context, firmID int64, rawToken string) (*models.PortalSession, error) {
	trimmed := strings.TrimSpace(rawToken)
	if trimmed == "" {
		return nil, nil
	}
	hash := Sha256Hex(trimmed)
	sess, err := model.Query[models.PortalSession]().WhereEq("firm_id", firmID).WhereEq("token_hash", hash).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil || !ConstTimeEq(sess.TokenHash, hash) {
		return nil, err
	}
	now := date.Now(ctx).UTC()
	if sess.RevokedAt != nil || sess.ExpiresAt.Before(now) || sess.LastActivityAt.Add(SessionIdle).Before(now) {
		return nil, nil
	}
	return &sess, nil
}

// LogoutSession revokes the current portal session.
func LogoutSession(ctx context.Context, client AuthenticatedClient, ip, ua *string) error {
	now := date.Now(ctx).UTC()
	sess := client.Session
	if err := model.Update(ctx, &sess, db.Values{"revoked_at": now}); err != nil {
		return err
	}
	return RecordAudit(ctx, client.Firm.ID, &client.Contact.ID, nil, nil, "portal.logout", ip, ua, nil)
}

// LogoutEverywhere revokes all sessions and login tokens for the authenticated client.
func LogoutEverywhere(ctx context.Context, client AuthenticatedClient, ip, ua *string) error {
	if err := RevokeAllForContact(ctx, client.Firm.ID, client.Contact.ID); err != nil {
		return err
	}
	return RecordAudit(ctx, client.Firm.ID, &client.Contact.ID, nil, nil, "portal.logout_everywhere", ip, ua, nil)
}
