package courtevents

import (
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// refuse is a 422 on one field.
func refuse(field, message string) error {
	var errs validation.Errors
	errs.Add(field, message)

	return &web.InputError{Fields: errs}
}

// linkableCase is the case a form links: one the member may see. Anything else
// is one message, so the field cannot probe for sealed cases.
func linkableCase(r *web.Request, caseID *int64) error {
	viewer, err := legalcase.RequireViewer(r)
	if err != nil {
		return auth.Deny("Seu usuário não pertence a este escritório.")
	}
	visible, err := viewer.CanViewLinked(r, caseID)
	if err != nil {
		return err
	}
	if !visible {
		return refuse("legal_case_id", "Selecione um processo do escritório.")
	}

	return nil
}

// ensureResponsible refuses a member who is not active in the firm, unless the
// record already had them.
func ensureResponsible(r *web.Request, id, current *int64) error {
	if id == nil || (current != nil && *id == *current) {
		return nil
	}
	active, err := team.IsActiveMember(r, tenancy.FirmID(r), *id)
	if err != nil || active {
		return err
	}

	return refuse("responsible_user_id", "Selecione um membro ativo do escritório.")
}

// parseLocal reads a `datetime-local` value as a São Paulo wall-clock time and
// returns the UTC instant.
func parseLocal(field, value string) (time.Time, error) {
	at, err := time.ParseInLocation(localFormat, value, zone.Location)
	if err != nil {
		return at, refuse(field, invalidMoment)
	}

	return at.UTC(), nil
}

// parseOptionalLocal is parseLocal for a field the member may leave blank.
func parseOptionalLocal(field string, value *string) (*time.Time, error) {
	if value == nil {
		return nil, nil
	}
	at, err := parseLocal(field, *value)
	if err != nil {
		return nil, err
	}

	return &at, nil
}

// findCase is the case behind a record, or a 404 when the member may not see it.
func findCase(r *web.Request, caseID int64) (*models.LegalCase, error) {
	return legalcase.FindVisible(r, caseID)
}
