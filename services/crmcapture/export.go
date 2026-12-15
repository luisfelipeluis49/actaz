package crmcapture

import (
	"context"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// ExportedCaptureEntry is one channel capture entry in an LGPD portability export.
type ExportedCaptureEntry struct {
	ID                 int64   `json:"id"`
	Channel            string  `json:"channel"`
	EntryPoint         *string `json:"entry_point"`
	Status             string  `json:"status"`
	PotentialDuplicate bool    `json:"potential_duplicate"`
	NeedsHumanReply    bool    `json:"needs_human_reply"`
	MatchedBy          *string `json:"matched_by"`
	CapturedAt         int64   `json:"captured_at"`
}

// ExportForContact returns a contact's channel capture entries ordered
// chronologically for LGPD data-subject portability.
func ExportForContact(ctx context.Context, firmID, contactID int64) ([]ExportedCaptureEntry, error) {
	rows, err := model.Query[models.ChannelCaptureEntry]().
		WhereEq("firm_id", firmID).WhereEq("contact_id", contactID).
		OrderBy("captured_at").OrderBy("id").Get(ctx)
	if err != nil {
		return nil, err
	}

	out := make([]ExportedCaptureEntry, 0, len(rows))
	for _, e := range rows {
		out = append(out, ExportedCaptureEntry{
			ID: e.ID, Channel: e.Channel, EntryPoint: e.EntryPoint, Status: e.Status,
			PotentialDuplicate: e.PotentialDuplicate, NeedsHumanReply: e.NeedsHumanReply,
			MatchedBy: e.MatchedBy, CapturedAt: e.CapturedAt.Unix(),
		})
	}

	return out, nil
}
