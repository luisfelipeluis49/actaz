package portal

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/portal"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"go.laravel.com/model"
)

// InviteContact handles POST /erp/crm/contacts/{id}/portal/convite.
func InviteContact(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManagePortal()); err != nil {
		return web.Fail(err)
	}
	contact, err := findFirmContact(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := inviteAndAudit(r, contact); err != nil {
		return web.Fail(err)
	}
	return web.Redirect(fmt.Sprintf("/erp/crm/contacts/%d", contact.ID)).With("status", "Acesso ao Portal do Cliente habilitado.")
}

func inviteAndAudit(r *web.Request, contact models.Contact) error {
	if err := checkInvitableContact(contact); err != nil {
		return err
	}
	firm, actor := *tenancy.CurrentFirm(r), models.CurrentUser(r).ID
	ip, ua := reqMeta(r)
	if _, err := portal.InviteContact(r, firm, contact, actor, ip, ua); err != nil {
		return err
	}
	return recordErpPortalActivity(r, firm.ID, actor, "contact.portal_invited", "contact", contact.ID)
}

// SuspendContact handles POST /erp/crm/contacts/{id}/portal/suspender.
func SuspendContact(r *web.Request) *web.Response {
	return transitionContactPortal(r, portal.SuspendAccess, "contact.portal_suspended", "Acesso ao Portal do Cliente suspenso.")
}

// RevokeContact handles POST /erp/crm/contacts/{id}/portal/revogar.
func RevokeContact(r *web.Request) *web.Response {
	return transitionContactPortal(r, portal.RevokeAccess, "contact.portal_revoked", "Acesso ao Portal do Cliente revogado.")
}

func transitionContactPortal(r *web.Request, fn func(context.Context, int64, int64, int64, *string, *string) error, action, msg string) *web.Response {
	if err := auth.Authorize(r, policies.ManagePortal()); err != nil {
		return web.Fail(err)
	}
	contact, err := findFirmContact(r)
	if err != nil {
		return web.Fail(err)
	}
	firmID, actor := tenancy.CurrentFirm(r).ID, models.CurrentUser(r).ID
	ip, ua := reqMeta(r)
	if err := fn(r, firmID, contact.ID, actor, ip, ua); err != nil {
		return web.Fail(err)
	}
	if err := recordErpPortalActivity(r, firmID, actor, action, "contact", contact.ID); err != nil {
		return web.Fail(err)
	}
	return web.Redirect(fmt.Sprintf("/erp/crm/contacts/%d", contact.ID)).With("status", msg)
}

func findFirmContact(r *web.Request) (models.Contact, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return models.Contact{}, err
	}
	c, err := model.Query[models.Contact]().WhereEq("firm_id", tenancy.CurrentFirm(r).ID).WhereEq("id", id).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return models.Contact{}, httperr.NotFound()
	}
	if err != nil {
		return models.Contact{}, err
	}
	if err := auth.Authorize(r, policies.ViewContacts()); err != nil {
		return models.Contact{}, err
	}
	return c, nil
}

func checkInvitableContact(c models.Contact) error {
	if c.AnonymizedAt != nil {
		return httperr.Field("portal", "Contato anonimizado não pode acessar o portal.")
	}
	if c.Email == nil || strings.TrimSpace(*c.Email) == "" {
		return httperr.Field("portal", "Cadastre um e-mail no contato antes de convidar para o portal.")
	}
	return nil
}

func recordErpPortalActivity(r *web.Request, firmID, actorID int64, action, subjType string, subjID int64) error {
	_, err := models.RecordActivity(r, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: action,
		SubjectType: subjType, SubjectID: &subjID, Metadata: map[string]any{},
	})
	return err
}
