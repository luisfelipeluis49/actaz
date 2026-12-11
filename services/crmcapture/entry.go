package crmcapture

import (
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// recordEntry writes the inbox row; its external ID makes a retry idempotent.
func (r *run) recordEntry(res resolved) (models.ChannelCaptureEntry, error) {
	candidates := res.candidates
	if candidates == nil {
		candidates = []int64{}
	}

	entry := models.ChannelCaptureEntry{
		FirmID: r.firmID, ContactID: res.contact.ID, InteractionID: res.interactionID, Channel: string(r.channel),
		EntryPoint: optional(r.payload.EntryPoint), ExternalID: optional(trimmed(r.payload.ExternalID)),
		WhatsappThreadID: r.payload.WhatsappThreadID, PortalRequirementID: r.payload.PortalRequirementID,
		PotentialDuplicate: res.duplicate, DuplicateCandidateID: db.JSON[[]int64]{V: candidates},
		NeedsHumanReply: r.payload.NeedsHumanReply, CapturedAt: r.now,
	}
	if res.matchedBy != nil {
		by := string(*res.matchedBy)
		entry.MatchedBy = &by
	}

	return entry, model.Create(r.ctx, &entry)
}
