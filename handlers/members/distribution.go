package members

import (
	"context"
	"database/sql"
	"errors"
	"slices"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// DistributionInput toggles automatic CRM lead distribution for the firm.
type DistributionInput struct {
	Enabled *bool `json:"enabled"`
}

// Authorize passes authenticated requests to the handler's administrator check.
func (DistributionInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules ensures enabled is supplied.
func (f *DistributionInput) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.Enabled, rule.Required))
}

// PracticeAreasInput sets the practice areas handled by a firm member.
type PracticeAreasInput struct {
	PracticeAreas []string `json:"practice_areas"`
}

// Authorize passes authenticated requests to the handler's administrator check.
func (PracticeAreasInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules allows empty lists; individual area validation runs after firm scoping.
func (f *PracticeAreasInput) Rules() validation.Rules {
	return validation.For(f)
}

// UpdateDistribution handles PATCH /adm/lead-distribution.
func UpdateDistribution(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageDistribution()); err != nil {
		return web.Fail(err)
	}
	input, err := r.Validate[DistributionInput]()
	if err != nil {
		return web.Fail(err)
	}
	if _, err := db.Exec(r, "UPDATE firms SET crm_auto_distribution_enabled = ?, updated_at = now() WHERE id = ?",
		*input.Enabled, tenancy.FirmID(r)); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(teamPage).With("status", "Distribuição automática atualizada.")
}

// UpdatePracticeAreas handles PATCH /adm/users/{member_id}/practice-areas.
func UpdatePracticeAreas(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageDistribution()); err != nil {
		return web.Fail(err)
	}
	member, err := activeMemberFromRoute(r)
	if err != nil {
		return web.Fail(err)
	}
	input, err := r.Validate[PracticeAreasInput]()
	if err != nil {
		return web.Fail(err)
	}
	if err := savePracticeAreas(r, member.FirmID, member.ID, input.PracticeAreas); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(teamPage).With("status", "Áreas de atuação atualizadas.")
}

func activeMemberFromRoute(r *web.Request) (models.FirmUser, error) {
	member, err := model.Query[models.FirmUser]().Scope(tenancy.InCurrentFirm[models.FirmUser](r)).
		WhereNull("removed_at").FromRoute(r, "member_id")
	if errors.Is(err, sql.ErrNoRows) {
		return models.FirmUser{}, httperr.NotFound()
	}

	return member, err
}

func savePracticeAreas(r *web.Request, firmID, memberID int64, areas []string) error {
	if err := validatePracticeAreas(areas); err != nil {
		return err
	}

	return db.Transaction(r, func(ctx context.Context) error {
		if err := crmfunnel.LockFunnel(ctx, firmID); err != nil {
			return err
		}
		if _, err := db.SelectOne[int64](ctx, "SELECT id FROM firm_user WHERE firm_id = ? AND id = ? AND removed_at IS NULL FOR SHARE",
			firmID, memberID); err != nil {
			return httperr.NotFound()
		}

		return replacePracticeAreas(ctx, firmID, memberID, areas)
	})
}

func validatePracticeAreas(areas []string) error {
	if len(areas) > len(models.PracticeAreas) {
		return httperr.Field("practice_areas", "Selecione áreas de atuação válidas.")
	}
	for _, area := range areas {
		if !slices.Contains(models.PracticeAreas, area) {
			return httperr.Field("practice_areas", "Selecione áreas de atuação válidas.")
		}
	}

	return nil
}

func replacePracticeAreas(ctx context.Context, firmID, memberID int64, areas []string) error {
	if _, err := db.Exec(ctx, "DELETE FROM firm_user_practice_areas WHERE firm_id = ? AND firm_user_id = ?",
		firmID, memberID); err != nil {
		return err
	}
	for _, area := range areas {
		if _, err := db.Exec(ctx, `INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area)
			VALUES (?, ?, ?) ON CONFLICT DO NOTHING`, firmID, memberID, area); err != nil {
			return err
		}
	}

	return nil
}
