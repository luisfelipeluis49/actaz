package crmcapture

import (
	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmevents"
)

const openCardSQL = `SELECT o.id FROM opportunities o
	WHERE o.firm_id = ? AND o.contact_id = ? AND o.status = 'open'
	ORDER BY COALESCE((SELECT max(i.occurred_at) FROM contact_interactions i
		WHERE i.firm_id = o.firm_id AND i.opportunity_id = o.id), o.created_at) DESC, o.id
	LIMIT 1 FOR UPDATE`

// recordInteraction writes the message as an inbound entry on the contact's
// most recently active open opportunity. The manual channel needs one: a lead
// without an open card is a 404.
func (r *run) recordInteraction(res *resolved, hit matchResult) error {
	cardID, err := r.openCardID(res.contact.ID)
	if err != nil {
		return err
	}

	if r.channel.matchesOpenLeadsOnly() && cardID == nil {
		return httperrNotFound()
	}

	if r.payload.SkipInteractionOnMatch {
		return nil
	}

	return r.logInbound(res, cardID, hit.By)
}

func (r *run) logInbound(res *resolved, cardID *int64, by MatchedBy) error {
	entry, err := r.createInteraction(res.contact.ID, cardID)
	if err != nil {
		return err
	}

	res.interactionID = &entry.ID

	return r.logAttachedOnManual(res.contact.ID, cardID, entry.ID, by)
}

// logAttachedOnManual audits only the staff's own attach, never a public one.
func (r *run) logAttachedOnManual(contactID int64, cardID *int64, entryID int64, by MatchedBy) error {
	if !r.channel.matchesOpenLeadsOnly() {
		return nil
	}

	return r.logAttached(contactID, cardID, entryID, by)
}

func (r *run) openCardID(contactID int64) (*int64, error) {
	cards, err := db.Select[int64](r.ctx, openCardSQL, r.firmID, contactID)
	if err != nil || len(cards) == 0 {
		return nil, err
	}

	return &cards[0], nil
}

func (r *run) createInteraction(contactID int64, cardID *int64) (models.ContactInteraction, error) {
	channel := string(r.channel)
	summary := crypt.NewEncrypted(r.summary())
	entry := models.ContactInteraction{
		FirmID: r.firmID, ContactID: contactID, OpportunityID: cardID, AuthorUserID: r.payload.ActorUserID,
		Channel: &channel, EntryPoint: optional(r.payload.EntryPoint), Kind: r.kind(), Direction: "entrada",
		OccurredAt: r.now, Summary: &summary,
	}
	if err := model.Create(r.ctx, &entry); err != nil {
		return entry, err
	}

	return entry, crmevents.InteractionLogged(r.ctx, crmevents.Interaction{
		FirmID: r.firmID, Actor: r.payload.ActorUserID, ContactID: contactID, ID: entry.ID, Direction: entry.Direction,
	})
}

func (r *run) kind() string {
	if r.payload.InteractionKind != "" {
		return r.payload.InteractionKind
	}

	switch r.channel {
	case Whatsapp:
		return "whatsapp"
	case ClientPortal:
		return "documentos"
	}

	return "nota"
}

// summary joins subject and description, or names the channel when the lead
// wrote nothing.
func (r *run) summary() string {
	subject, description := r.payload.Subject, r.payload.Description
	switch {
	case subject != "" && description != "":
		return subject + "\n\n" + description
	case subject != "":
		return subject
	case description != "":
		return description
	}

	return map[Channel]string{
		Whatsapp: "Interação via WhatsApp", ClientPortal: "Interação no portal do cliente",
		WebsiteForm: "Contato pelo formulário do site", WebsiteChatbot: "Contato pelo chatbot do site",
		Manual: "Registro manual de atendimento",
	}[r.channel]
}

func (r *run) logAttached(contactID int64, cardID *int64, interactionID int64, by MatchedBy) error {
	_, err := models.RecordActivity(r.ctx, models.Activity{
		FirmID: &r.firmID, UserID: r.payload.ActorUserID, Action: "crm.contact.duplicate_attached", SubjectType: "contact", SubjectID: &contactID,
		Metadata: map[string]any{"contact_id": contactID, "opportunity_id": cardID, "interaction_id": interactionID, "matched_by": string(by)},
	})

	return err
}

// flagDuplicate logs a possible duplicate for the staff inbox. It never merges.
func (r *run) flagDuplicate(contactID int64, candidates []int64, by *MatchedBy) error {
	if len(candidates) == 0 {
		return nil
	}

	metadata := map[string]any{"contact_id": contactID, "candidate_ids": candidates, "channel": string(r.channel)}
	if by != nil {
		metadata["matched_by"] = string(*by)
	}

	_, err := models.RecordActivity(r.ctx, models.Activity{
		FirmID: &r.firmID, UserID: r.payload.ActorUserID, Action: "crm.contact.potential_duplicate_flagged",
		SubjectType: "contact", SubjectID: &contactID, Metadata: metadata,
	})

	return err
}

func (r *run) logContactCreated(contact models.Contact) error {
	return crmevents.ContactCreated(r.ctx, r.firmID, r.payload.ActorUserID, contact.ID, string(contact.Source))
}
