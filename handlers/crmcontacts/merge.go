package crmcontacts

import (
	"database/sql"
	"errors"
	"fmt"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmdedupe"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// MergeTarget is a candidate contact returned by GET /erp/crm/contatos/{id}/destinos.
type MergeTarget struct {
	ID          int64   `db:"id" json:"id"`
	Name        string  `db:"name" json:"name"`
	Email       *string `db:"email" json:"email"`
	Phone       *string `db:"phone" json:"phone"`
	ContactType string  `db:"contact_type" json:"contact_type"`
}

// MergeInput validates POST /erp/crm/contatos/{id}/mesclar.
type MergeInput struct {
	TargetContactID int64 `json:"target_contact_id"`
}

// Authorize ensures the user is authenticated before input validation.
func (MergeInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules ensures target_contact_id is present.
func (f *MergeInput) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.TargetContactID, rule.Required))
}

// MergeTargets handles GET /erp/crm/contatos/{id}/destinos.
func MergeTargets(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.EraseContact()); err != nil {
		return web.Fail(err)
	}
	source, err := findContact(r)
	if err != nil {
		return web.Fail(err)
	}
	targets, err := queryMergeTargets(r, source.FirmID, source.ID)
	if err != nil {
		return web.Fail(err)
	}

	return web.JSON(targets).WithHeader("Cache-Control", "private, no-store")
}

func queryMergeTargets(r *web.Request, firmID, sourceID int64) ([]MergeTarget, error) {
	filters, err := r.Query[Filters]()
	if err != nil {
		return nil, err
	}
	term := trim(filters.Q)
	if term == "" {
		return []MergeTarget{}, nil
	}
	like := "%" + escapeLike(term) + "%"
	rows, err := db.Select[MergeTarget](r, `SELECT id, name, email, phone, contact_type FROM contacts
		WHERE firm_id = ? AND id <> ? AND anonymized_at IS NULL
		  AND (name ILIKE ? ESCAPE '\' OR email ILIKE ? ESCAPE '\' OR phone ILIKE ? ESCAPE '\')
		ORDER BY name ASC, id ASC LIMIT 20`, firmID, sourceID, like, like, like)
	if rows == nil {
		rows = []MergeTarget{}
	}

	return rows, err
}

// Merge handles POST /erp/crm/contatos/{id}/mesclar.
func Merge(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.EraseContact()); err != nil {
		return web.Fail(err)
	}
	source, err := findContact(r)
	if err != nil {
		return web.Fail(err)
	}
	input, err := validateMergeTarget(r, source.FirmID)
	if err != nil {
		return web.Fail(err)
	}
	if err := crmdedupe.Merge(r, models.CurrentUser(r).ID, source.FirmID, source.ID, input.TargetContactID); err != nil {
		return web.Fail(err)
	}
	inertia.ClearHistory(r)

	return web.Redirect(fmt.Sprintf("/erp/crm/contacts/%d", input.TargetContactID))
}

func validateMergeTarget(r *web.Request, firmID int64) (MergeInput, error) {
	if ref, err := r.Bind[MergeInput](); err == nil && ref.TargetContactID > 0 {
		if err := ensureContactInFirm(r, firmID, ref.TargetContactID); err != nil {
			return MergeInput{}, err
		}
	}
	input, err := r.Validate[MergeInput]()
	if err != nil {
		return MergeInput{}, err
	}

	return input, ensureContactInFirm(r, firmID, input.TargetContactID)
}

func ensureContactInFirm(r *web.Request, firmID, id int64) error {
	_, err := model.Query[models.Contact]().WhereEq("firm_id", firmID).WhereEq("id", id).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.NotFound()
	}

	return err
}
