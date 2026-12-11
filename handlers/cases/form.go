package cases

import (
	"fmt"

	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Create renders the empty case form.
func Create(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.CreateCase()); err != nil {
		return web.Fail(err)
	}

	return renderForm(r, nil)
}

// Edit renders the form of a case the member may see and change. Opening a
// sealed case's edit page is logged.
func Edit(r *web.Request) *web.Response {
	row, err := routeCase(r)
	if err == nil {
		err = auth.Authorize(r, policies.UpdateCase(row))
	}
	if err == nil {
		err = logOpened(r, row)
	}
	if err != nil {
		return web.Fail(err)
	}

	return renderForm(r, row)
}

// logOpened records the view of a sealed case and the open of a confidential one.
func logOpened(r *web.Request, row *models.LegalCase) error {
	actor := models.CurrentUser(r).ID
	if err := legalcase.RecordView(r, row, actor, legalcase.SurfaceCaseEdit); err != nil {
		return err
	}
	purpose := "case_edit"

	return legalcase.RecordOpen(r, row, actor, &purpose)
}

func renderForm(r *web.Request, row *models.LegalCase) *web.Response {
	page, err := formPage(r, row)
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, page)
}

func formPage(r *web.Request, row *models.LegalCase) (pages.CaseForm, error) {
	clients, err := firmClients(r)
	if err != nil {
		return pages.CaseForm{}, err
	}
	members, err := firmMembers(r)
	if err != nil {
		return pages.CaseForm{}, err
	}
	page := pages.CaseForm{
		Firm: *tenancy.CurrentFirm(r), Clients: clients, Members: members, PracticeAreas: areaOptions(),
		CanManageSealed: tenancy.Can(r, policies.PermissionSealedManage),
	}

	return withCase(r, page, row)
}

// withCase fills the edit form with the case and its responsible lawyer.
func withCase(r *web.Request, page pages.CaseForm, row *models.LegalCase) (pages.CaseForm, error) {
	if row == nil {
		return page, nil
	}
	view := viewOf(row)
	page.LegalCase = &view
	members, err := withInactive(r, page.Members, row.ResponsibleUserID)
	page.Members = members

	return page, err
}

// withInactive keeps a deactivated responsible lawyer in the select, marked as
// inactive, so editing a case does not silently drop them.
func withInactive(r *web.Request, members []pages.Person, current *int64) ([]pages.Person, error) {
	if current == nil {
		return members, nil
	}
	for _, m := range members {
		if m.ID == *current {
			return members, nil
		}
	}
	names, err := userNames(r, []int64{*current})
	if name, ok := names[*current]; ok {
		members = append(members, pages.Person{ID: *current, Name: fmt.Sprintf("%s (inativo)", name)})
	}

	return members, err
}
