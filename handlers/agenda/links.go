package agenda

import (
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	support "github.com/luisfelipeluis49/actaz/support/agenda"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// ensureMember rejects an assignee who is not an active member of the firm.
// It returns nil when the link is acceptable.
func ensureMember(r *web.Request, userID *int64, field string) *web.Response {
	if userID == nil {
		return nil
	}
	found, err := model.Query[models.FirmUser]().Scope(tenancy.InCurrentFirm[models.FirmUser](r)).
		WhereEq("user_id", *userID).WhereEq("active", true).WhereEq("status", models.MemberActive).
		WhereNull("removed_at").Exists(r)
	if err != nil {
		return web.Fail(err)
	}
	if !found {
		return web.Invalid(field, "Selecione um membro ativo do escritório.")
	}

	return nil
}

// ensureLinkableCase rejects a case of another firm, a sealed case the member
// is not allowed to see, or any case when they may not view cases. All get one
// message, so the field cannot probe for sealed cases.
func ensureLinkableCase(r *web.Request, caseID *int64) *web.Response {
	viewer, _ := support.ViewerOf(r)
	visible, err := viewer.CanViewLinked(r, caseID)
	if err != nil {
		return web.Fail(err)
	}
	if !visible {
		return web.Invalid("legal_case_id", "Selecione um processo do escritório.")
	}

	return nil
}

// firstRefusal returns the first non-nil response, so a handler checks every
// link in one line.
func firstRefusal(checks ...func() *web.Response) *web.Response {
	for _, check := range checks {
		if res := check(); res != nil {
			return res
		}
	}

	return nil
}
