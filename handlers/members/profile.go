package members

import (
	"context"
	"database/sql"
	"errors"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/event"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/events"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/sod"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// UpdateProfileInput validates updating a firm member's profile and supervision.
type UpdateProfileInput struct {
	ProfileID              int64   `json:"profile_id"`
	SupervisionKind        *string `json:"supervision_kind"`
	SupervisorMembershipID *int64  `json:"supervisor_membership_id"`
	Revision               int64   `json:"revision"`
}

// Authorize passes authenticated users to the handler's ManageMembers check.
func (UpdateProfileInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules requires profile_id and revision.
func (f *UpdateProfileInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.ProfileID, rule.Required),
		rule.Field(&f.Revision, rule.Required),
	)
}

// UpdateProfile handles PATCH /adm/users/{member_id}.
func UpdateProfile(r *web.Request) *web.Response {
	member, err := findMember(r)
	if err != nil {
		return web.Fail(err)
	}
	input, err := r.Validate[UpdateProfileInput]()
	if err != nil {
		return web.Fail(err)
	}
	if err := runProfileUpdateTx(r, member.FirmID, member.ID, input); err != nil {
		return web.Fail(err)
	}

	message, err := profileUpdatedMessage(r, input.ProfileID)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(teamPage).With("status", message)
}

func runProfileUpdateTx(r *web.Request, firmID, memberID int64, input UpdateProfileInput) error {
	return db.Transaction(r, func(ctx context.Context) error {
		if err := crmfunnel.LockFunnel(ctx, firmID); err != nil {
			return err
		}
		member, err := loadActiveMember(ctx, firmID, memberID)
		if err != nil {
			return err
		}
		profileName, err := loadProfileName(ctx, input.ProfileID)
		if err != nil {
			return err
		}

		return applyProfileUpdate(ctx, r, member, profileName, input)
	})
}

func applyProfileUpdate(ctx context.Context, r *web.Request, member models.FirmUser, profileName string, input UpdateProfileInput) error {
	supervised := profileName == models.ProfileSupervisedLawyer
	if needsSupervisionAuth(supervised, member, input) && !canManageSupervision(r) {
		return httperr.Forbidden()
	}
	kind, err := resolveSupervisionKind(supervised, member.SupervisionKind, input.SupervisionKind)
	if err != nil {
		return err
	}
	if err := validateSupervisor(ctx, member.FirmID, member.ID, supervised, input.SupervisorMembershipID); err != nil {
		return err
	}

	if err := guardDemotion(ctx, member, input.ProfileID); err != nil {
		return err
	}

	return persistProfileUpdate(ctx, r, member, kind, input)
}

// guardDemotion keeps the last team manager from losing the management profile.
func guardDemotion(ctx context.Context, member models.FirmUser, newProfileID int64) error {
	if newProfileID == member.ProfileID {
		return nil
	}

	manages, err := team.ProfileManagesTeam(ctx, newProfileID)
	if err != nil || manages {
		return err
	}

	return team.EnsureNotLastManager(ctx, member)
}

func needsSupervisionAuth(supervised bool, member models.FirmUser, input UpdateProfileInput) bool {
	return supervised || member.SupervisionKind != nil || input.SupervisorMembershipID != nil || input.SupervisionKind != nil
}

func canManageSupervision(r *web.Request) bool {
	member := tenancy.From(r)

	return member != nil && member.Profile.Name == models.ProfileAdministrator
}

func resolveSupervisionKind(supervised bool, existing, requested *string) (*string, error) {
	if !supervised {
		return nil, nil
	}
	kind := "estagiario"
	if existing != nil {
		kind = *existing
	}
	if requested != nil {
		kind = *requested
	}
	if kind != "estagiario" && kind != "advogado_supervisionado" {
		return nil, httperr.Field("supervision_kind", "Selecione um tipo de supervisão válido.")
	}

	return &kind, nil
}

func validateSupervisor(ctx context.Context, firmID, memberID int64, supervised bool, supervisorID *int64) error {
	if supervisorID == nil {
		return nil
	}
	if !supervised || *supervisorID == memberID {
		return httperr.Field("supervisor_membership_id", "Selecione um advogado supervisor ativo do escritório.")
	}
	_, err := db.SelectOne[int64](ctx,
		`SELECT m.id FROM firm_user AS m
		 JOIN profiles AS p ON p.id = m.profile_id
		 WHERE m.firm_id = ? AND m.id = ? AND m.active AND m.removed_at IS NULL
		   AND p.name IN ('Administrator', 'AutonomousLawyer') FOR SHARE`,
		firmID, *supervisorID)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.Field("supervisor_membership_id", "Selecione um advogado supervisor ativo do escritório.")
	}

	return err
}

func persistProfileUpdate(ctx context.Context, r *web.Request, member models.FirmUser, kind *string, input UpdateProfileInput) error {
	_, err := db.SelectOne[int64](ctx,
		`UPDATE firm_user SET profile_id = ?, supervision_kind = ?, supervisor_membership_id = ?,
			revision = revision + 1, updated_at = now()
		 WHERE firm_id = ? AND id = ? AND removed_at IS NULL AND revision = ?
		 RETURNING id`,
		input.ProfileID, kind, input.SupervisorMembershipID, member.FirmID, member.ID, input.Revision)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.Field("member", "Os dados deste membro foram alterados em outra aba. Atualize a página e tente novamente.")
	}
	if err != nil {
		return err
	}

	return event.Dispatch(ctx, events.UserProfileUpdated{
		FirmID: member.FirmID, ActorUserID: models.CurrentUser(r).ID, TargetUserID: member.UserID, ProfileID: input.ProfileID,
	})
}

func loadActiveMember(ctx context.Context, firmID, memberID int64) (models.FirmUser, error) {
	member, err := db.SelectOne[models.FirmUser](ctx,
		"SELECT * FROM firm_user WHERE firm_id = ? AND id = ? AND removed_at IS NULL", firmID, memberID)
	if errors.Is(err, sql.ErrNoRows) {
		return member, httperr.NotFound()
	}

	return member, err
}

func loadProfileName(ctx context.Context, profileID int64) (string, error) {
	name, err := db.SelectOne[string](ctx, "SELECT name FROM profiles WHERE id = ?", profileID)
	if errors.Is(err, sql.ErrNoRows) {
		return "", httperr.Field("profile_id", "Perfil inválido.")
	}

	return name, err
}

// profileUpdatedMessage is the flash of a saved profile: when the profile holds
// both sides of a segregation-of-duties pair, it carries the warning.
func profileUpdatedMessage(ctx context.Context, profileID int64) (string, error) {
	keys, err := profileKeys(ctx, profileID)
	if err != nil {
		return "", err
	}

	conflicts := sod.ProfileConflicts(keys)
	if len(conflicts) == 0 {
		return "Perfil de acesso atualizado com sucesso.", nil
	}

	titles := make([]string, 0, len(conflicts))
	for _, c := range conflicts {
		titles = append(titles, c.TitlePT)
	}

	return "Perfil de acesso atualizado com sucesso. Aviso de segregação de funções (SoD): este perfil acumula pares conflitantes (" +
		strings.Join(titles, "; ") + ").", nil
}
