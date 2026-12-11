package cases

import (
	"strings"

	"go.laravel.com/date"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/cnj"
	"github.com/luisfelipeluis49/actaz/support/money"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// attributes are the validated form values after the firm checks and the
// normalization of judicial-only fields.
type attributes struct {
	CaseType          string
	Text              models.CaseText
	Status            string
	Court             *string
	CourtUnit         *string
	District          *string
	State             *string
	Instance          *string
	Phase             *string
	PracticeArea      *string
	CauseValueCents   *int64
	OpenedOn          *date.Date
	ClosedOn          *date.Date
	ContactID         *int64
	ResponsibleUserID *int64
}

// resolve checks the client and the responsible lawyer against the firm and
// normalizes the form. currentResponsible is the case's stored lawyer: keeping
// them is allowed even if they were deactivated since, so an unrelated edit does
// not fail or clear it.
func resolve(r *web.Request, in CaseInput, currentResponsible *int64) (attributes, *web.Response) {
	if refusal := checkOwners(r, in, currentResponsible); refusal != nil {
		return attributes{}, refusal
	}
	judicial := in.CaseType == models.CaseTypeJudicial
	only := func(value *string) *string {
		if judicial {
			return blankToNil(value)
		}

		return nil
	}

	return attributes{
		CaseType: caseTypeOf(judicial), Text: textOf(in, only), Status: in.Status, Court: only(in.Court), CourtUnit: only(in.CourtUnit),
		District: only(in.District), State: only(in.State), Instance: only(in.Instance), Phase: only(in.Phase),
		PracticeArea: in.PracticeArea, CauseValueCents: centsOf(in.CauseValue), OpenedOn: in.OpenedOn, ClosedOn: in.ClosedOn,
		ContactID: in.ContactID, ResponsibleUserID: in.ResponsibleUserID,
	}, nil
}

func caseTypeOf(judicial bool) string {
	if judicial {
		return models.CaseTypeJudicial
	}

	return models.CaseTypeExtrajudicial
}

// textOf is the free text of the form. A number that does not parse is dropped;
// the form rule already refused it.
func textOf(in CaseInput, only func(*string) *string) models.CaseText {
	var number *string
	if in.CaseNumber != nil {
		if parsed, err := cnj.Parse(*in.CaseNumber); err == nil {
			canonical := parsed.String()
			number = only(&canonical)
		}
	}

	return models.CaseText{
		Title: in.Title, CaseNumber: number, Subject: in.Subject, OpposingParty: in.OpposingParty, Description: in.Description,
	}
}

func blankToNil(value *string) *string {
	if value == nil || strings.TrimSpace(*value) == "" {
		return nil
	}

	return value
}

func centsOf(amount *string) *int64 {
	if amount == nil {
		return nil
	}
	if cents, ok := money.ParseBRL(*amount); ok {
		return &cents
	}

	return nil
}

// checkOwners requires the client and the responsible lawyer to belong to the
// firm; both problems are reported together.
func checkOwners(r *web.Request, in CaseInput, currentResponsible *int64) *web.Response {
	var invalid validation.Errors
	if err := checkClient(r, in.ContactID, &invalid); err != nil {
		return web.Fail(err)
	}
	if !sameID(in.ResponsibleUserID, currentResponsible) {
		if err := checkLawyer(r, in.ResponsibleUserID, &invalid); err != nil {
			return web.Fail(err)
		}
	}
	if len(invalid) == 0 {
		return nil
	}

	return web.InvalidErrors(invalid)
}

func checkClient(r *web.Request, id *int64, invalid *validation.Errors) error {
	if id == nil {
		return nil
	}
	ok, err := model.Query[models.Contact]().Scope(tenancy.InCurrentFirm[models.Contact](r)).WhereEq("id", *id).Exists(r)
	if err == nil && !ok {
		invalid.Add("contact_id", "Escolha um cliente cadastrado neste escritório.")
	}

	return err
}

func checkLawyer(r *web.Request, id *int64, invalid *validation.Errors) error {
	if id == nil {
		return nil
	}
	active, err := team.IsActiveMember(r, tenancy.FirmID(r), *id)
	if err == nil && !active {
		invalid.Add("responsible_user_id", "Escolha um responsável ativo neste escritório.")
	}

	return err
}

func sameID(a, b *int64) bool { return a != nil && b != nil && *a == *b }
