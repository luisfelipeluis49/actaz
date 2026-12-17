package userlifecycle

import (
	"context"
	"database/sql"
	"errors"
	"strings"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/hash"
	"go.laravel.com/mail"
	"go.laravel.com/model"
	"go.laravel.com/str"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/membermail"
)

// InviteParams names who invites whom to which firm.
type InviteParams struct {
	Firm                   models.Firm
	ActorUserID            int64
	Name                   string
	Email                  string
	ProfileID              int64
	SupervisionKind        *string
	SupervisorMembershipID *int64
	BaseOrigin             string
}

type inviteTarget struct {
	name, email string
	profile     models.Profile
	kind        *string
}

// Invite creates the invited membership (and the user, when the e-mail is new)
// and mails the accept link. It returns the membership ID and the raw token.
func Invite(ctx context.Context, p InviteParams) (int64, string, error) {
	target, err := resolveInvite(ctx, p)
	if err != nil {
		return 0, "", err
	}

	token := str.Random(48)
	expires := date.Now(ctx).Add(InviteTTLDays * 24 * time.Hour)
	membershipID, userID, err := storeInvite(ctx, p, target, token, expires)
	if err != nil {
		return 0, "", err
	}

	if err := logInvite(ctx, p, membershipID, userID, expires); err != nil {
		return 0, "", err
	}

	return membershipID, token, sendInvite(ctx, p.Firm.Name, target.name, target.email, p.BaseOrigin, token)
}

func resolveInvite(ctx context.Context, p InviteParams) (inviteTarget, error) {
	name, email := strings.TrimSpace(p.Name), strings.ToLower(strings.TrimSpace(p.Email))
	if name == "" {
		return inviteTarget{}, httperr.Field("name", "Informe o nome do membro.")
	}
	if email == "" {
		return inviteTarget{}, httperr.Field("email", "Informe o e-mail do membro.")
	}

	profile, err := model.Query[models.Profile]().Find(ctx, p.ProfileID)
	if err != nil {
		return inviteTarget{}, err
	}

	kind, err := inviteSupervision(ctx, p, profile)

	return inviteTarget{name: name, email: email, profile: profile, kind: kind}, err
}

func inviteSupervision(ctx context.Context, p InviteParams, profile models.Profile) (*string, error) {
	supervised := profile.Name == models.ProfileSupervisedLawyer
	kind, err := supervisionKind(supervised, p.SupervisionKind, nil)
	if err != nil || p.SupervisorMembershipID == nil {
		return kind, err
	}

	eligible, err := eligibleSupervisor(ctx, p.Firm.ID, *p.SupervisorMembershipID)
	if err != nil {
		return nil, err
	}
	if !supervised || !eligible {
		return nil, httperr.Field("supervisor_membership_id", "Selecione um advogado supervisor ativo do escritório.")
	}

	return kind, nil
}

func supervisionKind(supervised bool, given, current *string) (*string, error) {
	if !supervised {
		return nil, nil
	}

	kind := "estagiario"
	switch {
	case given != nil:
		kind = *given
	case current != nil:
		kind = *current
	}
	if kind != "estagiario" && kind != "advogado_supervisionado" {
		return nil, httperr.Field("supervision_kind", "Selecione um tipo de supervisão válido.")
	}

	return &kind, nil
}

func eligibleSupervisor(ctx context.Context, firmID, membershipID int64) (bool, error) {
	rows, err := db.Select[idRow](ctx, `SELECT fu.id FROM firm_user fu JOIN profiles p ON p.id = fu.profile_id
		WHERE fu.firm_id = ? AND fu.id = ? AND fu.active = true AND fu.status = 'ativo' AND fu.removed_at IS NULL
		AND p.name IN ('Administrator', 'AutonomousLawyer')`, firmID, membershipID)

	return len(rows) > 0, err
}

func storeInvite(ctx context.Context, p InviteParams, t inviteTarget, token string, expires time.Time) (int64, int64, error) {
	var membershipID, userID int64

	err := db.Transaction(ctx, func(ctx context.Context) error {
		if err := crmfunnel.LockFunnel(ctx, p.Firm.ID); err != nil {
			return err
		}

		var err error
		if userID, err = inviteeUser(ctx, p.Firm.ID, t); err != nil {
			return err
		}

		membershipID, err = insertInvitedMembership(ctx, p, t, userID, token, expires)

		return err
	})

	return membershipID, userID, err
}

func inviteeUser(ctx context.Context, firmID int64, t inviteTarget) (int64, error) {
	existing, err := model.Query[models.User]().WhereEq("email", t.email).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return createInvitedUser(ctx, t)
	}
	if err != nil {
		return 0, err
	}

	rows, err := db.Select[idRow](ctx, `SELECT id FROM firm_user WHERE firm_id = ? AND user_id = ?`, firmID, existing.ID)
	if err != nil {
		return 0, err
	}
	if len(rows) > 0 {
		return 0, httperr.Field("email", "Este e-mail já possui vínculo ou convite registrado neste escritório.")
	}

	return existing.ID, nil
}

func createInvitedUser(ctx context.Context, t inviteTarget) (int64, error) {
	hashed, err := hash.Make(ctx, str.Random(64))
	if err != nil {
		return 0, err
	}

	user := models.User{Name: t.name, Email: t.email, Password: hashed}
	err = model.Create(ctx, &user)

	return user.ID, err
}

func insertInvitedMembership(ctx context.Context, p InviteParams, t inviteTarget, userID int64, token string, expires time.Time) (int64, error) {
	now := date.Now(ctx)

	return db.SelectOne[int64](ctx, `INSERT INTO firm_user (firm_id, user_id, profile_id, active, status, invited_by_user_id,
		invited_at, invite_expires_at, invite_token_hash, supervision_kind, supervisor_membership_id, revision,
		created_at, updated_at)
		VALUES (?, ?, ?, false, ?, ?, ?, ?, ?, ?, ?, 1, ?, ?) RETURNING id`,
		p.Firm.ID, userID, p.ProfileID, statusInvited, p.ActorUserID, now, expires, HashInviteToken(token),
		t.kind, p.SupervisorMembershipID, now, now)
}

func logInvite(ctx context.Context, p InviteParams, membershipID, userID int64, expires time.Time) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &p.Firm.ID, UserID: &p.ActorUserID, Action: "firm_user.invited", SubjectType: "User", SubjectID: &userID,
		Metadata: map[string]any{
			"membership_id": membershipID, "profile_id": p.ProfileID, "expires_at": expires.UTC().Format(time.RFC3339),
		},
	})

	return err
}

func sendInvite(ctx context.Context, firmName, name, email, origin, token string) error {
	url := strings.TrimRight(origin, "/") + "/convites/" + token

	return mail.To(mail.Address{Email: email}).Send(ctx, membermail.Invite{
		FirmName: firmName, InviteeName: name, AcceptURL: url, TTLDays: InviteTTLDays,
	})
}
