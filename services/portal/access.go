package portal

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// FindAccess returns the portal access record for a contact if present.
func FindAccess(ctx context.Context, firmID, contactID int64) (*models.PortalAccess, error) {
	acc, err := model.Query[models.PortalAccess]().
		WhereEq("firm_id", firmID).WhereEq("contact_id", contactID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	return &acc, nil
}

// InviteContact creates or re-invites a contact's portal access.
func InviteContact(ctx context.Context, firm models.Firm, contact models.Contact, actorUserID int64, ip, ua *string) (models.PortalAccess, error) {
	now := date.Now(ctx).UTC()
	acc, err := upsertInvitedAccess(ctx, firm.ID, contact.ID, actorUserID, now)
	if err != nil {
		return models.PortalAccess{}, err
	}
	if err := RecordAudit(ctx, firm.ID, &contact.ID, nil, &actorUserID, "portal.access.invited", ip, ua, nil); err != nil {
		return models.PortalAccess{}, err
	}
	return acc, nil
}

func upsertInvitedAccess(ctx context.Context, firmID, contactID, actorUserID int64, now any) (models.PortalAccess, error) {
	existing, err := FindAccess(ctx, firmID, contactID)
	if err != nil {
		return models.PortalAccess{}, err
	}
	if existing != nil {
		err = model.Update(ctx, existing, db.Values{
			"status": "convidado", "invited_by_id": actorUserID, "invited_at": now,
			"suspended_at": nil, "revoked_at": nil, "legal_basis": "lgpd_7_v", "privacy_notice_version": PrivacyNoticeVersion,
		})
		return *existing, err
	}
	return insertInvitedAccess(ctx, firmID, contactID, actorUserID, now)
}

func insertInvitedAccess(ctx context.Context, firmID, contactID, actorUserID int64, now any) (models.PortalAccess, error) {
	if _, err := db.Exec(ctx, `INSERT INTO portal_accesses
(firm_id, contact_id, status, invited_by_id, invited_at, legal_basis, privacy_notice_version, created_at, updated_at)
VALUES (?, ?, 'convidado', ?, ?, 'lgpd_7_v', ?, ?, ?)`, firmID, contactID, actorUserID, now, PrivacyNoticeVersion, now, now); err != nil {
		return models.PortalAccess{}, err
	}
	out, err := FindAccess(ctx, firmID, contactID)
	if err != nil || out == nil {
		return models.PortalAccess{}, err
	}
	return *out, nil
}

// SuspendAccess suspends portal access and revokes active sessions/tokens.
func SuspendAccess(ctx context.Context, firmID, contactID, actorUserID int64, ip, ua *string) error {
	return transitionAccess(ctx, firmID, contactID, actorUserID, "suspenso", "suspended_at", "portal.access.suspended", ip, ua)
}

// RevokeAccess revokes portal access and active sessions/tokens.
func RevokeAccess(ctx context.Context, firmID, contactID, actorUserID int64, ip, ua *string) error {
	return transitionAccess(ctx, firmID, contactID, actorUserID, "revogado", "revoked_at", "portal.access.revoked", ip, ua)
}

func transitionAccess(ctx context.Context, firmID, contactID, actorUserID int64, status, tsCol, auditAction string, ip, ua *string) error {
	acc, err := FindAccess(ctx, firmID, contactID)
	if err != nil {
		return err
	}
	if acc == nil {
		return httperr.NotFound()
	}
	now := date.Now(ctx).UTC()
	if err := model.Update(ctx, acc, db.Values{"status": status, tsCol: now}); err != nil {
		return err
	}
	if err := RevokeAllForContact(ctx, firmID, contactID); err != nil {
		return err
	}
	return RecordAudit(ctx, firmID, &contactID, nil, &actorUserID, auditAction, ip, ua, nil)
}

// RevokeAllForContact revokes all active sessions and deletes login tokens for a contact.
func RevokeAllForContact(ctx context.Context, firmID, contactID int64) error {
	now := date.Now(ctx).UTC()
	if _, err := db.Exec(ctx, `UPDATE portal_sessions SET revoked_at = ?, updated_at = ?
WHERE firm_id = ? AND contact_id = ? AND revoked_at IS NULL`, now, now, firmID, contactID); err != nil {
		return err
	}
	_, err := db.Exec(ctx, "DELETE FROM portal_login_tokens WHERE firm_id = ? AND contact_id = ?", firmID, contactID)
	return err
}

// DisableForCase clears portal visibility on child publications, deadlines, and document requests.
func DisableForCase(ctx context.Context, firmID, caseID int64) error {
	for _, q := range []string{
		`UPDATE publications SET portal_visible = false, portal_summary_encrypted = NULL,
		 portal_summary_draft_encrypted = NULL, portal_summary_approved_by_id = NULL,
		 portal_summary_approved_at = NULL WHERE firm_id = ? AND legal_case_id = ? AND portal_visible = true`,
		`UPDATE deadlines SET portal_visible = false WHERE firm_id = ? AND legal_case_id = ? AND portal_visible = true`,
		`UPDATE document_requirements SET portal_requested = false, portal_instruction_encrypted = NULL,
		 portal_due_on = NULL, portal_client_message_encrypted = NULL
		 WHERE firm_id = ? AND legal_case_id = ? AND portal_requested = true`,
	} {
		if _, err := db.Exec(ctx, q, firmID, caseID); err != nil {
			return err
		}
	}
	return nil
}

// OnCaseSealChange disables portal visibility whenever a case is sealed.
func OnCaseSealChange(ctx context.Context, firmID, caseID int64, sealed bool) error {
	if !sealed {
		return nil
	}
	return DisableForCase(ctx, firmID, caseID)
}
