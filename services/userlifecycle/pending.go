package userlifecycle

import (
	"context"
	"strings"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/hash"
	"go.laravel.com/model"
	"go.laravel.com/str"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// Pending is an open, unexpired invitation found by its raw token.
type Pending struct {
	MembershipID int64 `db:"id"`
	FirmID       int64 `db:"firm_id"`
	UserID       int64 `db:"user_id"`
}

// FindPending returns the open invitation the raw token names, or nil.
func FindPending(ctx context.Context, token string) (*Pending, error) {
	rows, err := db.Select[Pending](ctx, `SELECT id, firm_id, user_id FROM firm_user
		WHERE invite_token_hash = ? AND status = ? AND removed_at IS NULL AND invite_expires_at > ? LIMIT 1`,
		HashInviteToken(token), statusInvited, date.Now(ctx))
	if err != nil || len(rows) == 0 {
		return nil, err
	}

	return &rows[0], nil
}

// Resend rotates the token of an open invitation, extends it and mails the new
// link. The revision is the one the page showed.
func Resend(ctx context.Context, firm models.Firm, actorID, memberID, revision int64, origin string) (string, error) {
	token := str.Random(48)
	now := date.Now(ctx)
	expires := now.Add(InviteTTLDays * 24 * time.Hour)

	userID, err := rotateToken(ctx, firm.ID, actorID, memberID, revision, token, now, expires)
	if err != nil {
		return "", err
	}

	user, err := model.Query[models.User]().Find(ctx, userID)
	if err != nil {
		return "", err
	}

	return token, resendLogAndMail(ctx, firm, actorID, memberID, user, origin, token, expires)
}

// rotateToken stores the hash of a new token on the open invitation and returns the invitee's user ID.
func rotateToken(ctx context.Context, firmID, actorID, memberID, revision int64, token string, now, expires time.Time) (int64, error) {
	rows, err := db.Select[idRow](ctx, `UPDATE firm_user SET invite_token_hash = ?, invited_at = ?, invite_expires_at = ?,
		invited_by_user_id = ?, revision = revision + 1, updated_at = ?
		WHERE id = ? AND firm_id = ? AND status = ? AND removed_at IS NULL AND revision = ? RETURNING user_id AS id`,
		HashInviteToken(token), now, expires, actorID, now, memberID, firmID, statusInvited, revision)
	if err != nil {
		return 0, err
	}
	if len(rows) == 0 {
		return 0, MemberError(msgStale)
	}

	return rows[0].ID, nil
}

func resendLogAndMail(ctx context.Context, firm models.Firm, actorID, memberID int64, user models.User, origin, token string, expires time.Time) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firm.ID, UserID: &actorID, Action: "firm_user.invite_resent", SubjectType: "User", SubjectID: &user.ID,
		Metadata: map[string]any{"membership_id": memberID, "expires_at": expires.UTC().Format(time.RFC3339)},
	})
	if err != nil {
		return err
	}

	return sendInvite(ctx, firm.Name, user.Name, user.Email, origin, token)
}

// Cancel deletes an open invitation, and the user when the invitation was all
// that user had (never verified, no other membership).
func Cancel(ctx context.Context, firmID, actorID, memberID, revision int64) error {
	userID, err := deleteInvite(ctx, firmID, memberID, revision)
	if err != nil {
		return err
	}
	if err := dropOrphanInvitee(ctx, userID); err != nil {
		return err
	}

	_, err = models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: "firm_user.invite_cancelled", SubjectType: "User", SubjectID: &userID,
		Metadata: map[string]any{"membership_id": memberID},
	})

	return err
}

func deleteInvite(ctx context.Context, firmID, memberID, revision int64) (int64, error) {
	rows, err := db.Select[idRow](ctx, `DELETE FROM firm_user WHERE id = ? AND firm_id = ? AND status = ?
		AND removed_at IS NULL AND revision = ? RETURNING user_id AS id`, memberID, firmID, statusInvited, revision)
	if err != nil {
		return 0, err
	}
	if len(rows) == 0 {
		return 0, MemberError(msgStale)
	}

	return rows[0].ID, nil
}

func dropOrphanInvitee(ctx context.Context, userID int64) error {
	others, err := db.Select[idRow](ctx, `SELECT id FROM firm_user WHERE user_id = ? LIMIT 1`, userID)
	if err != nil || len(others) > 0 {
		return err
	}

	_, err = db.Exec(ctx, `DELETE FROM users WHERE id = ? AND email_verified_at IS NULL AND deleted_at IS NULL`, userID)

	return err
}

// claim marks the invitation accepted. It returns false when another request
// claimed it first or it expired meanwhile.
func claim(ctx context.Context, p *Pending, token string, onlyUser *int64) (bool, error) {
	now := date.Now(ctx)
	query := `UPDATE firm_user SET status = 'ativo', active = true, accepted_at = ?, invite_token_hash = NULL,
		invite_expires_at = NULL, last_accessed_at = ?, revision = revision + 1, updated_at = ?
		WHERE id = ? AND status = ? AND invite_token_hash = ? AND invite_expires_at > ?`
	args := []any{now, now, now, p.MembershipID, statusInvited, HashInviteToken(token), now}
	if onlyUser != nil {
		query += ` AND user_id = ?`
		args = append(args, *onlyUser)
	}

	rows, err := db.Select[idRow](ctx, query+` RETURNING id`, args...)

	return len(rows) > 0, err
}

func logAccepted(ctx context.Context, p *Pending, userID int64) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &p.FirmID, UserID: &userID, Action: "firm_user.invite_accepted", SubjectType: "User", SubjectID: &userID,
		Metadata: map[string]any{"membership_id": p.MembershipID},
	})

	return err
}

// AcceptNew accepts the invitation of a brand-new account: it sets the
// password (and the name, when given) and verifies the e-mail.
func AcceptNew(ctx context.Context, token string, name *string, password string) (models.User, error) {
	p, err := FindPending(ctx, token)
	if err != nil {
		return models.User{}, err
	}
	if p == nil {
		return models.User{}, httperr.Field("token", "Este convite é inválido ou já expirou.")
	}

	user, err := model.Query[models.User]().Find(ctx, p.UserID)
	if err != nil {
		return user, err
	}
	if existing, err := IsExistingAccount(ctx, user); err != nil || existing {
		return user, existingOrErr(err)
	}

	return claimNew(ctx, p, token, user, name, password)
}

func existingOrErr(err error) error {
	if err != nil {
		return err
	}

	return httperr.Field("token", "Esta conta já existe. Autentique-se com sua senha atual para aceitar o convite.")
}

func claimNew(ctx context.Context, p *Pending, token string, user models.User, name *string, password string) (models.User, error) {
	claimed, err := claim(ctx, p, token, nil)
	if err != nil {
		return user, err
	}
	if !claimed {
		return user, httperr.Field("token", "Este convite já foi utilizado ou expirou.")
	}

	return user, finishNew(ctx, p, &user, name, password)
}

func finishNew(ctx context.Context, p *Pending, user *models.User, name *string, password string) error {
	hashed, err := hash.Make(ctx, password)
	if err != nil {
		return err
	}

	values := db.Values{"password": hashed}
	if name != nil && strings.TrimSpace(*name) != "" {
		values["name"] = strings.TrimSpace(*name)
	}
	if user.EmailVerifiedAt == nil {
		values["email_verified_at"] = date.Now(ctx)
	}
	if err := model.Update(ctx, user, values); err != nil {
		return err
	}

	return logAccepted(ctx, p, user.ID)
}

// pendingFor is the open invitation of the token, which must belong to the user.
func pendingFor(ctx context.Context, token string, userID int64) (*Pending, error) {
	p, err := FindPending(ctx, token)
	if err != nil {
		return nil, err
	}
	if p == nil {
		return nil, httperr.Field("token", "Este convite é inválido ou já expirou.")
	}
	if p.UserID != userID {
		return nil, httperr.Field("token", "Este convite pertence a outro usuário. Autentique-se com a conta convidada.")
	}

	return p, nil
}

// AcceptExisting accepts the invitation for the signed-in (or password-proven)
// owner of an existing account; name and password stay as they are.
func AcceptExisting(ctx context.Context, token string, userID int64) error {
	p, err := pendingFor(ctx, token, userID)
	if err != nil {
		return err
	}

	claimed, err := claim(ctx, p, token, &userID)
	if err != nil {
		return err
	}
	if !claimed {
		return httperr.Field("token", "Este convite já foi utilizado ou expirou.")
	}

	return logAccepted(ctx, p, userID)
}
