// Package oabregistrations manages the lawyers' OAB registrations from the
// users page (#27). Nothing is backfilled; managers enter the data.
package oabregistrations

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/oab"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const (
	usersPath   = "/adm/users"
	subjectType = "MemberOabRegistration"
)

// StoreForm registers an OAB registration.
type StoreForm struct {
	Number string `json:"number"`
	State  string `json:"state"`
	Kind   string `json:"kind"`
}

// Authorize sends guests to the login page; the handler checks the ability.
func (StoreForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules requires the three fields, with the Rust messages.
func (f *StoreForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Number, rule.Required.Message("Informe o número da inscrição."),
			rule.Max(16).Message("Use no máximo :max caracteres.")),
		rule.Field(&f.State, rule.Required.Message("Selecione a seccional."),
			rule.In(oab.Sections...).Message("Selecione uma das 27 seccionais da OAB.")),
		rule.Field(&f.Kind, rule.Required.Message("Selecione o tipo de inscrição."),
			rule.In(models.OABPrincipal, models.OABSupplementary).Message("Selecione um tipo de inscrição válido.")),
	)
}

// UpdateForm turns a registration on or off.
type UpdateForm struct {
	Active *bool `json:"active"`
}

// Authorize sends guests to the login page; the handler checks the ability.
func (UpdateForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules requires the flag.
func (f *UpdateForm) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.Active, rule.Required))
}

// Store handles POST /adm/users/{member_id}/oab.
func Store(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageOABRegistrations()); err != nil {
		return web.Fail(err)
	}

	member, form, err := storeInput(r)
	if err != nil {
		return web.Fail(err)
	}

	if err := register(r, member, form); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(usersPath).With("status", "Inscrição na OAB cadastrada.")
}

func storeInput(r *web.Request) (models.FirmUser, StoreForm, error) {
	member, err := model.Query[models.FirmUser]().Scope(tenancy.InCurrentFirm[models.FirmUser](r)).
		FromRoute(r, "member_id")
	if err != nil {
		return member, StoreForm{}, notFoundOr(err)
	}

	form, err := r.Validate[StoreForm]()

	return member, form, err
}

func notFoundOr(err error) error {
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.NotFound()
	}

	return err
}

func register(ctx context.Context, member models.FirmUser, form StoreForm) error {
	number := oab.NormalizeNumber(form.Number)
	if number == "" {
		return httperr.Field("number", "Informe apenas os números da inscrição (e a letra final, se houver).")
	}
	if err := checkAvailable(ctx, member, number, form); err != nil {
		return err
	}

	id, err := db.SelectOne[int64](ctx, `INSERT INTO member_oab_registrations (firm_id, user_id, number, state, kind, active,
		created_at, updated_at) VALUES (?, ?, ?, ?, ?, true, now(), now()) RETURNING id`,
		member.FirmID, member.UserID, number, form.State, form.Kind)
	if err != nil {
		return err
	}

	return logChange(ctx, member.FirmID, "oab_registration.created", id,
		map[string]any{"user_id": member.UserID, "state": form.State, "kind": form.Kind})
}

func checkAvailable(ctx context.Context, member models.FirmUser, number string, form StoreForm) error {
	taken, err := exists(ctx, `SELECT 1 FROM member_oab_registrations WHERE firm_id = ? AND number = ? AND state = ?`,
		member.FirmID, number, form.State)
	if err != nil {
		return err
	}
	if taken {
		return httperr.Field("number", "Esta inscrição já está cadastrada no escritório.")
	}
	if form.Kind != models.OABPrincipal {
		return nil
	}

	return checkNoPrincipal(ctx, member)
}

func checkNoPrincipal(ctx context.Context, member models.FirmUser) error {
	has, err := exists(ctx, `SELECT 1 FROM member_oab_registrations WHERE firm_id = ? AND user_id = ? AND kind = ? AND active`,
		member.FirmID, member.UserID, models.OABPrincipal)
	if err == nil && has {
		return httperr.Field("kind", "Este membro já tem uma inscrição principal ativa; cadastre a nova como suplementar.")
	}

	return err
}

func exists(ctx context.Context, query string, args ...any) (bool, error) {
	rows, err := db.Select[int64](ctx, `SELECT 1 WHERE EXISTS (`+query+`)`, args...)

	return len(rows) > 0, err
}

func logChange(ctx context.Context, firmID int64, action string, id int64, metadata map[string]any) error {
	actor := models.CurrentUser(ctx).ID
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actor, Action: action, SubjectType: subjectType, SubjectID: &id, Metadata: metadata,
	})

	return err
}

func findInFirm(r *web.Request) (models.MemberOABRegistration, error) {
	row, err := model.Query[models.MemberOABRegistration]().Scope(tenancy.InCurrentFirm[models.MemberOABRegistration](r)).
		FromRoute(r, "id")
	if err != nil {
		return row, notFoundOr(err)
	}

	return row, auth.Authorize(r, policies.ManageOABRegistration(&row))
}

// Update handles PATCH /adm/oab/{id}.
func Update(r *web.Request) *web.Response {
	row, err := findInFirm(r)
	if err != nil {
		return web.Fail(err)
	}

	form, err := r.Validate[UpdateForm]()
	if err != nil {
		return web.Fail(err)
	}

	if row.Active != *form.Active {
		if err := setActive(r, row, *form.Active); err != nil {
			return web.Fail(err)
		}
	}

	return web.Redirect(usersPath).With("status", "Inscrição na OAB atualizada.")
}

func setActive(ctx context.Context, row models.MemberOABRegistration, active bool) error {
	if _, err := db.Exec(ctx, `UPDATE member_oab_registrations SET active = ?, updated_at = now() WHERE id = ? AND firm_id = ?`,
		active, row.ID, row.FirmID); err != nil {
		return err
	}

	action := "oab_registration.deactivated"
	if active {
		action = "oab_registration.activated"
	}

	return logChange(ctx, row.FirmID, action, row.ID, map[string]any{"user_id": row.UserID})
}

// Destroy handles DELETE /adm/oab/{id}.
func Destroy(r *web.Request) *web.Response {
	row, err := findInFirm(r)
	if err != nil {
		return web.Fail(err)
	}

	if _, err := db.Exec(r, `DELETE FROM member_oab_registrations WHERE id = ? AND firm_id = ?`, row.ID, row.FirmID); err != nil {
		return web.Fail(err)
	}
	if err := logChange(r, row.FirmID, "oab_registration.deleted", row.ID, map[string]any{"user_id": row.UserID}); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(usersPath).With("status", "Inscrição na OAB removida.")
}
