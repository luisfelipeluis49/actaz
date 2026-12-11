// Package cases serves the case registry: the list, the create and edit forms
// and the confidentiality level (Jurídico, #23). A case's real text is read
// through legalcase.TextOf, only for a case the member may see.
package cases

import (
	"strconv"

	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/money"
	"github.com/luisfelipeluis49/actaz/support/practiceareas"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const showPrefix = "/erp/juridico/cases/"

// showPath is the dossier of a case.
func showPath(id int64) string { return showPrefix + strconv.FormatInt(id, 10) }

// firmMembers are the active members, for the responsible lawyer select.
func firmMembers(r *web.Request) ([]pages.Person, error) {
	members, err := team.Members(r, tenancy.FirmID(r))
	people := make([]pages.Person, 0, len(members))
	for _, m := range members {
		people = append(people, pages.Person{ID: m.ID, Name: m.Name})
	}

	return people, err
}

// firmClients are the firm's contacts, by name.
func firmClients(r *web.Request) ([]pages.Person, error) {
	rows, err := model.Query[models.Contact]().Scope(tenancy.InCurrentFirm[models.Contact](r)).OrderBy("name").OrderBy("id").Get(r)
	people := make([]pages.Person, 0, len(rows))
	for _, c := range rows {
		people = append(people, pages.Person{ID: c.ID, Name: c.Name})
	}

	return people, err
}

// contactNames maps the firm's contact ids to their names.
func contactNames(r *web.Request, ids []int64) (map[int64]string, error) {
	names := map[int64]string{}
	if len(ids) == 0 {
		return names, nil
	}
	rows, err := model.Query[models.Contact]().Scope(tenancy.InCurrentFirm[models.Contact](r)).WhereIn("id", ids).Get(r)
	for _, c := range rows {
		names[c.ID] = c.Name
	}

	return names, err
}

// userNames maps user ids to their names.
func userNames(r *web.Request, ids []int64) (map[int64]string, error) {
	names := map[int64]string{}
	if len(ids) == 0 {
		return names, nil
	}
	rows, err := model.Query[models.User]().WhereIn("id", ids).Get(r)
	for _, u := range rows {
		names[u.ID] = u.Name
	}

	return names, err
}

// areaOptions are the practice areas for a select.
func areaOptions() []pages.SelectOption {
	options := make([]pages.SelectOption, 0, len(practiceareas.All))
	for _, a := range practiceareas.All {
		options = append(options, pages.SelectOption{Value: a.Slug, Label: a.Title})
	}

	return options
}

// reais renders cents without the currency symbol, as the form fields take it.
func reais(cents *int64) *string {
	if cents == nil {
		return nil
	}
	text := money.FormatBRL(*cents)[len("R$ "):]

	return &text
}

// viewOf is the case as pages receive it.
func viewOf(c *models.LegalCase) pages.CaseView {
	text := legalcase.TextOf(c)

	return pages.CaseView{
		ID: c.ID, IsSealed: c.IsSealed, ConfidentialityLevel: c.EffectiveConfidentiality(), CaseType: c.CaseType,
		Title: text.Title, Status: c.Status, CaseNumber: text.CaseNumber, Court: c.Court, CourtUnit: c.CourtUnit,
		District: c.District, State: c.State, Instance: c.Instance, Phase: c.Phase, PracticeArea: c.PracticeArea,
		Subject: text.Subject, OpposingParty: text.OpposingParty, CauseValueCents: c.CauseValueCents,
		CauseValue: reais(c.CauseValueCents), OpenedOn: c.OpenedOn, ClosedOn: c.ClosedOn, Description: text.Description,
		ContactID: c.ContactID, ResponsibleUserID: c.ResponsibleUserID, Outcome: c.Outcome, OutcomeAt: c.OutcomeAt,
		OutcomeAmount: reais(c.OutcomeAmountCents), Revision: c.Revision, CreatedAt: c.CreatedAt, UpdatedAt: c.UpdatedAt,
	}
}
