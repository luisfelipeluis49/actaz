package crmcontacts

import (
	"context"
	"net/http"
	"strconv"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// TriageInput holds the encrypted triage fields updated by a supervised assistant.
type TriageInput struct {
	Subject     *string `json:"subject"`
	Description *string `json:"description"`
}

// Authorize passes authenticated users to the handler's opportunity policy check.
func (TriageInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules bounds subject and description lengths.
func (f *TriageInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Subject, rule.Max(200)),
		rule.Field(&f.Description, rule.Max(5000)),
	)
}

// UpdateTriage handles PATCH /erp/crm/oportunidades/{id}/triagem.
func UpdateTriage(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewContacts()); err != nil {
		return web.Fail(err)
	}
	opp, err := authorizedTriageOpportunity(r)
	if err != nil {
		return web.Fail(err)
	}
	form, err := r.Validate[TriageInput]()
	if err != nil {
		return web.Fail(err)
	}
	contactID, err := saveTriage(r, opp.FirmID, opp.ID, form)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect("/erp/crm/contacts/" + strconv.FormatInt(contactID, 10))
}

func authorizedTriageOpportunity(r *web.Request) (models.Opportunity, error) {
	opp, err := opportunityFromRoute(r)
	if err != nil {
		return models.Opportunity{}, err
	}

	return opp, auth.Authorize(r, policies.AssistOpportunity(&opp))
}

func opportunityFromRoute(r *web.Request) (models.Opportunity, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return models.Opportunity{}, httperr.NotFound()
	}

	return crmfunnel.FindOpportunity(r, tenancy.FirmID(r), id)
}

func saveTriage(r *web.Request, firmID, oppID int64, form TriageInput) (int64, error) {
	actorID := models.CurrentUser(r).ID
	var contactID int64
	err := db.Transaction(r, func(ctx context.Context) error {
		opp, err := lockTriageOpportunity(ctx, r, firmID, oppID)
		if err != nil {
			return err
		}
		contactID = opp.ContactID

		return writeTriageFields(ctx, firmID, oppID, contactID, actorID, form)
	})

	return contactID, err
}

func lockTriageOpportunity(ctx context.Context, r *web.Request, firmID, oppID int64) (models.Opportunity, error) {
	opp, err := crmfunnel.FindOpportunity(ctx, firmID, oppID)
	if err != nil {
		return models.Opportunity{}, err
	}
	if _, err := db.SelectOne[int64](ctx, "SELECT id FROM contacts WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, opp.ContactID); err != nil {
		return models.Opportunity{}, httperr.NotFound()
	}
	opp, err = crmfunnel.LockOpportunity(ctx, firmID, oppID)
	if err != nil {
		return models.Opportunity{}, err
	}

	return opp, auth.Authorize(r, policies.AssistOpportunity(&opp))
}

func writeTriageFields(ctx context.Context, firmID, oppID, contactID, actorID int64, form TriageInput) error {
	contact, err := model.Query[models.Contact]().WhereEq("firm_id", firmID).WhereEq("id", contactID).First(ctx)
	if err != nil {
		return httperr.NotFound()
	}
	if contact.AnonymizedAt != nil {
		return &web.Error{Status: http.StatusForbidden}
	}
	if err := persistEncryptedTriage(ctx, firmID, contactID, form); err != nil {
		return err
	}
	_, err = models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: "contact.triage_updated", SubjectType: "Contact", SubjectID: &contactID,
		Metadata: map[string]any{"contact_id": contactID, "opportunity_id": oppID},
	})

	return err
}

func persistEncryptedTriage(ctx context.Context, firmID, contactID int64, form TriageInput) error {
	enc, err := crypt.From(ctx)
	if err != nil {
		return err
	}
	subj, err := encryptOptional(enc, form.Subject)
	if err != nil {
		return err
	}
	desc, err := encryptOptional(enc, form.Description)
	if err != nil {
		return err
	}
	_, err = db.Exec(ctx, "UPDATE contacts SET subject = ?, description = ?, updated_at = ? WHERE firm_id = ? AND id = ?",
		subj, desc, date.Now(ctx).UTC(), firmID, contactID)

	return err
}

func encryptOptional(enc *crypt.Encrypter, val *string) (*string, error) {
	if val == nil || strings.TrimSpace(*val) == "" {
		return nil, nil
	}
	cipher, err := crypt.NewEncrypted(*val).Encrypt(enc)
	if err != nil {
		return nil, err
	}

	return &cipher, nil
}
