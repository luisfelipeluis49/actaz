package crmcontacts

import (
	"slices"
	"strconv"

	"go.laravel.com/auth"
	"go.laravel.com/inertia"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmcapture"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// RevokeConsent handles DELETE /erp/crm/contacts/{id}/consents/{purpose}.
func RevokeConsent(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageContacts()); err != nil {
		return web.Fail(err)
	}
	contact, err := findContact(r)
	if err != nil {
		return web.Fail(err)
	}
	purpose := r.PathValue("purpose")
	if !slices.Contains(models.ConsentPurposes, purpose) {
		return web.Fail(httperr.NotFound())
	}
	if err := crmcapture.RevokeConsent(r, contact.FirmID, contact.ID, models.CurrentUser(r).ID, purpose); err != nil {
		return web.Fail(err)
	}
	inertia.ClearHistory(r)

	return web.Redirect("/erp/crm/contacts/" + strconv.FormatInt(contact.ID, 10))
}
