package crmcapture

import (
	"net/http"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/brphone"
)

// SiteIntakeUnavailable is shown when a public capture cannot record consent
// because the firm published no revocation contact.
const SiteIntakeUnavailable = "O atendimento on-line está indisponível no momento."

// checkPublicConsentContact refuses a public consent when the firm has no way
// for the lead to revoke it (LGPD art. 8 §5).
func (r *run) checkPublicConsentContact() error {
	if r.payload.ActorUserID != nil || (!r.payload.Consents.SensitiveData && !r.payload.Consents.Newsletter) {
		return nil
	}

	firm, err := model.Find[models.Firm](r.ctx, r.firmID)
	if err != nil {
		return err
	}

	if hasRevocationContact(firm) {
		return nil
	}

	return &web.Error{Status: http.StatusForbidden, Message: SiteIntakeUnavailable}
}

func hasRevocationContact(firm models.Firm) bool {
	if identity := firm.PublicSiteIdentity; identity != nil && (identity.V.RevocationEmail != nil || identity.V.RevocationPhone != nil) {
		return true
	}

	return hasUsablePhone(firm.Phone) || firm.Slug == "gammaro-goncalves"
}

// attach records the message on the matched contact's open opportunity. The
// manual channel only attaches to a lead that has one.
func (r *run) attach(hit matchResult) (resolved, error) {
	contact, err := model.Query[models.Contact]().WhereEq("firm_id", r.firmID).WhereEq("id", hit.PrimaryID).First(r.ctx)
	if err != nil {
		return resolved{}, err
	}

	if err := r.checkActorIsActive(); err != nil {
		return resolved{}, err
	}

	by := hit.By
	res := resolved{contact: contact, matchedBy: &by, duplicate: hit.PotentialDuplicate, candidates: hit.CandidateIDs}
	if err := r.recordInteraction(&res, hit); err != nil {
		return resolved{}, err
	}

	return res, r.flagDuplicate(contact.ID, hit.CandidateIDs, &by)
}

func (r *run) checkActorIsActive() error {
	if r.payload.ActorUserID == nil {
		return nil
	}

	_, err := db.SelectOne[int64](r.ctx, "SELECT id FROM firm_user WHERE firm_id = ? AND user_id = ? AND active FOR KEY SHARE", r.firmID, *r.payload.ActorUserID)
	if err != nil {
		return httperrForbidden()
	}

	return nil
}

// create opens a new lead with its intake opportunity and follow-ups.
func (r *run) create(res resolved) (resolved, error) {
	contact := r.newContact()
	if err := model.Create(r.ctx, &contact); err != nil {
		return resolved{}, err
	}

	if err := r.openIntake(contact); err != nil {
		return resolved{}, err
	}

	res.contact, res.created = contact, true

	return res, r.flagDuplicate(contact.ID, res.candidates, nil)
}

func (r *run) openIntake(contact models.Contact) error {
	if err := r.sealDocument(contact.ID); err != nil {
		return err
	}

	err := crmfunnel.CreateInitialOpportunity(r.ctx, r.firmID, contact.ID, r.requestedOn, r.payload.ActorUserID, r.area())
	if err != nil {
		return err
	}

	return r.logContactCreated(contact)
}

func (r *run) newContact() models.Contact {
	name := trimmed(r.sender.Name)
	if name == "" {
		name = "Contato"
	}

	contact := models.Contact{
		FirmID: r.firmID, ContactType: models.ContactLead, Status: models.ContactNew, Source: models.ContactSource(r.channel), Name: name,
		Email: optional(r.sender.Email), Phone: optional(r.sender.Phone), LegalBasis: ptr("lgpd_7_v"),
	}
	contact.Subject, contact.Description = sealedText(r.payload.Subject), sealedText(r.payload.Description)
	if r.payload.PrivacyAcknowledged {
		now := r.now
		contact.PrivacyAcknowledgedAt = &now
	}

	return contact
}

// sealDocument stores the CPF or CNPJ encrypted, never in the clear.
func (r *run) sealDocument(contactID int64) error {
	digits, ok := NormalizeDocument(r.sender.Document)
	if !ok {
		return nil
	}

	encrypter, err := crypt.From(r.ctx)
	if err != nil {
		return err
	}

	sealed, err := crypt.NewEncrypted(digits).Encrypt(encrypter)
	if err != nil {
		return err
	}

	_, err = db.Exec(r.ctx, "UPDATE contacts SET tax_document_encrypted = ? WHERE firm_id = ? AND id = ?", sealed, r.firmID, contactID)

	return err
}

func hasUsablePhone(phone *string) bool {
	if phone == nil {
		return false
	}

	_, ok := brphone.Normalize(*phone)

	return ok
}
