// Package crmcapture serves the multichannel capture inbox (/erp/crm/captura)
// and its assignment and status transition actions.
package crmcapture

import (
	"slices"

	"go.laravel.com/auth"
	"go.laravel.com/inertia"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmcapture"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

var validChannels = []string{"manual", "website_form", "website_chatbot", "whatsapp", "client_portal"}

// CaptureQuery validates query filters for GET /erp/crm/captura.
type CaptureQuery struct {
	Canal     *string `json:"canal"`
	Status    *string `json:"status"`
	Atribuido *string `json:"atribuido"`
	Duplicado *string `json:"duplicado"`
	Resposta  *string `json:"resposta"`
}

// Authorize checks contact-view access.
func (CaptureQuery) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ViewContacts())
}

// Rules returns validation rules for capture inbox filters.
func (q *CaptureQuery) Rules() validation.Rules { return validation.For(q) }

// AssignInput validates POST /erp/crm/captura/{id}/atribuir.
type AssignInput struct {
	AssignedUserID   *int64 `json:"assigned_user_id"`
	ExpectedRevision int64  `json:"expected_revision"`
}

// Authorize checks contact-manage access.
func (AssignInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageContacts())
}

// Rules returns validation rules for inbox assignment.
func (a *AssignInput) Rules() validation.Rules { return validation.For(a) }

// UpdateStatusInput validates POST /erp/crm/captura/{id}/status.
type UpdateStatusInput struct {
	Status           string `json:"status"`
	ExpectedRevision int64  `json:"expected_revision"`
}

// Authorize checks contact-manage access.
func (UpdateStatusInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageContacts())
}

// Rules validates the target inbox status.
func (u *UpdateStatusInput) Rules() validation.Rules {
	return validation.For(u, rule.Field(&u.Status, rule.In("pending", "handled").Message("Selecione um status válido.")))
}

// Index handles GET /erp/crm/captura.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewContacts()); err != nil {
		return web.Fail(err)
	}
	q, err := r.Query[CaptureQuery]()
	if err != nil {
		return web.Fail(err)
	}
	page, err := buildCapturePage(r, q)
	if err != nil {
		return web.Fail(err)
	}

	inertia.EncryptHistory(r)
	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func buildCapturePage(r *web.Request, q CaptureQuery) (pages.Capture, error) {
	firm, user := *tenancy.CurrentFirm(r), models.CurrentUser(r)
	filters := parseCaptureFilters(q)
	entries, err := crmcapture.ListEntries(r, firm.ID, filters, user.ID)
	if err != nil {
		return pages.Capture{}, err
	}
	members, err := crmcapture.ListMembers(r, firm.ID)
	if err != nil {
		return pages.Capture{}, err
	}

	return pages.Capture{
		Firm: firm, Entries: entries, Members: members, CanManage: policies.ManageContacts()(r, user) == nil,
		Filters: pages.CaptureFilters{Canal: filters.Channel, Status: filters.Status, Atribuido: filters.Assigned,
			Duplicado: filters.PotentialDuplicateOnly, Resposta: filters.NeedsHumanReplyOnly},
	}, nil
}

func parseCaptureFilters(q CaptureQuery) crmcapture.InboxFilters {
	var ch, st *string
	if q.Canal != nil && slices.Contains(validChannels, *q.Canal) {
		ch = q.Canal
	}
	if q.Status != nil && (*q.Status == "pending" || *q.Status == "handled") {
		st = q.Status
	}

	return crmcapture.InboxFilters{
		Channel: ch, Status: st, Assigned: q.Atribuido,
		PotentialDuplicateOnly: q.Duplicado != nil && *q.Duplicado == "1",
		NeedsHumanReplyOnly:    q.Resposta != nil && *q.Resposta == "1",
	}
}

// Assign handles POST /erp/crm/captura/{id}/atribuir.
func Assign(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageContacts()); err != nil {
		return web.Fail(err)
	}
	entryID, err := r.PathInt("id")
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[AssignInput]()
	if err != nil {
		return web.Fail(err)
	}
	if _, err := crmcapture.AssignEntry(r, tenancy.CurrentFirm(r).ID, entryID, models.CurrentUser(r).ID, in.AssignedUserID, in.ExpectedRevision); err != nil {
		return web.Fail(err)
	}

	return web.Redirect("/erp/crm/captura")
}

// UpdateStatus handles POST /erp/crm/captura/{id}/status.
func UpdateStatus(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageContacts()); err != nil {
		return web.Fail(err)
	}
	entryID, err := r.PathInt("id")
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[UpdateStatusInput]()
	if err != nil {
		return web.Fail(err)
	}
	if _, err := crmcapture.UpdateStatus(r, tenancy.CurrentFirm(r).ID, entryID, models.CurrentUser(r).ID, in.Status, in.ExpectedRevision); err != nil {
		return web.Fail(err)
	}

	return web.Redirect("/erp/crm/captura")
}
