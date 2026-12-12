package deadlines

import (
	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const indexPath = "/erp/juridico/prazos"

// Create renders the form: the firm's cases that still accept a deadline, its
// members and the courts.
func Create(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.CreateDeadline()); err != nil {
		return web.Fail(err)
	}
	cases, err := firmCases(r)
	if err != nil {
		return web.Fail(err)
	}
	members, err := team.Members(r, tenancy.FirmID(r))
	if err != nil {
		return web.Fail(err)
	}
	courts, err := models.CourtOptions(r)
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, pages.DeadlineCreate{Firm: *tenancy.CurrentFirm(r), Cases: openCases(cases), Members: members, Courts: courts})
}

// Store computes the deadline with the engine and stores it with its trail.
func Store(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.CreateDeadline()); err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[StoreInput]()
	if err != nil {
		return web.Fail(err)
	}
	if err := store(r, in); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Prazo cadastrado com sucesso.")
}

func store(r *web.Request, in StoreInput) error {
	c, err := legalcase.FindVisible(r, *in.LegalCaseID)
	if err != nil {
		return err
	}
	req, err := buildRequest(in, c)
	if err != nil {
		return err
	}
	if err := checkAssignee(r, in.AssigneeID); err != nil {
		return err
	}
	actor := models.CurrentUser(r).ID
	_, err = deadlinecalc.Create(r, c, &actor, deadlinecalc.New{Title: in.Title, AssigneeID: in.AssigneeID, Request: req})

	return err
}

// checkAssignee refuses a person who is not an active member of the firm.
func checkAssignee(r *web.Request, id *int64) error {
	if id == nil {
		return nil
	}
	active, err := team.IsActiveMember(r, tenancy.FirmID(r), *id)
	if err != nil || active {
		return err
	}

	return fieldError{"assignee_id", "Selecione um responsável ativo do escritório."}.invalid()
}
