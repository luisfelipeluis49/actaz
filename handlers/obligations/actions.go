package obligations

import (
	"fmt"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/obligations"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

type storeLinks struct {
	caseID    *int64
	contactID *int64
	docID     *int64
	respID    *int64
}

// Store handles POST /erp/juridico/vencimentos.
func Store(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageDocumentObligations()); err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[ObligationInput]()
	if err != nil {
		return web.Fail(err)
	}
	newOb, err := parseStoreInput(r, tenancy.FirmID(r), in)
	if err != nil {
		return web.Fail(err)
	}
	id, err := svc.Create(r, tenancy.FirmID(r), models.CurrentUser(r).ID, newOb)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(fmt.Sprintf("%s?obligation=%d", indexPath, id)).With("status", "Vencimento cadastrado.")
}

func parseStoreInput(r *web.Request, firmID int64, in ObligationInput) (svc.NewObligation, error) {
	dueOn, err := parseDate("due_on", in.DueOn, "Informe a data de vencimento.")
	if err != nil {
		return svc.NewObligation{}, err
	}
	interval, err := optionalInt32("recurrence_interval_days", in.RecurrenceIntervalDays)
	if err != nil {
		return svc.NewObligation{}, err
	}
	endsOn, err := optionalDate("recurrence_ends_on", in.RecurrenceEndsOn)
	if err != nil {
		return svc.NewObligation{}, err
	}
	leads, err := parseInputLeads(in.LeadDays)
	if err != nil {
		return svc.NewObligation{}, err
	}

	return buildNewObligation(r, firmID, in, dueOn, interval, endsOn, leads)
}

func buildNewObligation(r *web.Request, firmID int64, in ObligationInput, dueOn date.Date, interval *int32, endsOn *date.Date, leads []int64) (svc.NewObligation, error) {
	links, err := parseStoreLinks(r, firmID, in)
	if err != nil {
		return svc.NewObligation{}, err
	}
	recKind := models.RecurrenceNone
	if in.RecurrenceKind != nil && strings.TrimSpace(*in.RecurrenceKind) != "" {
		recKind = *in.RecurrenceKind
	}

	return svc.NewObligation{
		Kind: in.Kind, Title: strings.TrimSpace(in.Title), Notes: in.Notes,
		LegalCaseID: links.caseID, ContactID: links.contactID, VaultDocumentID: links.docID,
		DueOn: dueOn, RecurrenceKind: recKind, RecurrenceIntervalDays: interval,
		RecurrenceEndsOn: endsOn, LeadDays: leads, ResponsibleUserID: links.respID,
	}, nil
}

func parseInputLeads(raw *string) ([]int64, error) {
	text := models.DefaultLeadDays
	if raw != nil && strings.TrimSpace(*raw) != "" {
		text = *raw
	}

	return svc.ParseLeadDays(text)
}

func parseStoreLinks(r *web.Request, firmID int64, in ObligationInput) (storeLinks, error) {
	var links storeLinks
	var err error
	if links.caseID, err = optionalID("legal_case_id", in.LegalCaseID); err != nil {
		return links, err
	}
	if links.contactID, err = optionalID("contact_id", in.ContactID); err != nil {
		return links, err
	}
	if links.docID, err = optionalID("vault_document_id", in.VaultDocumentID); err != nil {
		return links, err
	}
	if links.respID, err = optionalID("responsible_user_id", in.ResponsibleUserID); err != nil {
		return links, err
	}

	return links, checkVisibleLinks(r, firmID, links)
}

func checkVisibleLinks(r *web.Request, firmID int64, links storeLinks) error {
	if links.caseID != nil {
		if _, err := legalcase.FindVisible(r, *links.caseID); err != nil {
			return err
		}
	}
	if links.docID != nil {
		ok, err := svc.DocumentVisibleTo(r, firmID, *links.docID)
		if err != nil {
			return err
		}
		if !ok {
			return httperr.NotFound()
		}
	}

	return nil
}

// Close handles POST /erp/juridico/vencimentos/{id}/acao.
func Close(r *web.Request) *web.Response {
	in, err := r.Validate[ClosingInput]()
	if err != nil {
		return web.Fail(err)
	}
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	user, firmID := models.CurrentUser(r), tenancy.FirmID(r)
	if _, err := findActionable(r, user.ID, firmID, id); err != nil {
		return web.Fail(err)
	}

	return applyClose(r, firmID, user.ID, id, in)
}

func applyClose(r *web.Request, firmID, userID, id int64, in ClosingInput) *web.Response {
	rev, err := parseRevision(in.Revision)
	if err != nil {
		return web.Fail(err)
	}
	closing, msg, err := parseClosingAction(in.Action)
	if err != nil {
		return web.Fail(err)
	}
	nextDue, err := optionalDate("next_due_on", in.NextDueOn)
	if err != nil {
		return web.Fail(err)
	}
	if _, err := svc.Close(r, firmID, userID, id, rev, closing, in.Reason, nextDue); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", msg)
}

func parseClosingAction(action string) (svc.Closing, string, error) {
	switch action {
	case models.ObligationStatusCumprida:
		return svc.ClosingCumprida, "Vencimento marcado como cumprido.", nil
	case models.ObligationStatusRenovada:
		return svc.ClosingRenovada, "Vencimento renovado.", nil
	case models.ObligationStatusCancelada:
		return svc.ClosingCancelada, "Vencimento cancelado.", nil
	default:
		return "", "", httperr.Field("action", "Escolha uma ação válida.")
	}
}

// Snooze handles POST /erp/juridico/vencimentos/{id}/adiamento.
func Snooze(r *web.Request) *web.Response {
	in, err := r.Validate[SnoozeInput]()
	if err != nil {
		return web.Fail(err)
	}
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	user, firmID := models.CurrentUser(r), tenancy.FirmID(r)
	if _, err := findActionable(r, user.ID, firmID, id); err != nil {
		return web.Fail(err)
	}

	return applySnoozeRequest(r, firmID, user.ID, id, in)
}

func applySnoozeRequest(r *web.Request, firmID, userID, id int64, in SnoozeInput) *web.Response {
	rev, err := parseRevision(in.Revision)
	if err != nil {
		return web.Fail(err)
	}
	until, err := parseDate("until", in.Until, "Informe até quando adiar.")
	if err != nil {
		return web.Fail(err)
	}
	if err := svc.Snooze(r, firmID, userID, id, rev, until, in.Reason); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Alertas adiados.")
}

// Reassign handles POST /erp/juridico/vencimentos/{id}/responsavel.
func Reassign(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageDocumentObligations()); err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[ReassignInput]()
	if err != nil {
		return web.Fail(err)
	}
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	user, firmID := models.CurrentUser(r), tenancy.FirmID(r)
	if _, err := findVisible(r, user.ID, firmID, id); err != nil {
		return web.Fail(err)
	}

	return applyReassign(r, firmID, user.ID, id, in)
}

func applyReassign(r *web.Request, firmID, userID, id int64, in ReassignInput) *web.Response {
	rev, err := parseRevision(in.Revision)
	if err != nil {
		return web.Fail(err)
	}
	respID, err := optionalID("responsible_user_id", &in.ResponsibleUserID)
	if err != nil {
		return web.Fail(err)
	}
	if respID == nil {
		return web.Fail(httperr.Field("responsible_user_id", "Escolha um responsável."))
	}
	if err := svc.Reassign(r, firmID, userID, id, rev, *respID); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Responsável alterado.")
}
