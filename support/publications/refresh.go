package publications

import (
	"context"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// refresh handles a publication already stored. Same content: only last_seen_at.
// Changed content: the previous payload is kept as a revision, then updated.
// An unmatched one whose case now exists is linked (the late case).
func refresh(ctx context.Context, p *models.Publication, m *matcher, item Raw, c *counts) error {
	now := time.Now().UTC()
	lateCase, err := lateCaseFor(ctx, p, m, item)
	if err != nil {
		return err
	}
	if p.ContentSHA256 == item.ContentSHA256 && lateCase == nil {
		return model.Update(ctx, p, db.Values{"last_seen_at": now})
	}
	if p.ContentSHA256 != item.ContentSHA256 {
		if err := revise(ctx, p, item, c, now); err != nil {
			return err
		}
	}
	if lateCase != nil {
		return linkLate(ctx, p, *lateCase, now)
	}

	return nil
}

func lateCaseFor(ctx context.Context, p *models.Publication, m *matcher, item Raw) (*int64, error) {
	if p.LegalCaseID != nil || p.Status != models.PublicationUnmatched {
		return nil, nil
	}

	return m.caseFor(ctx, item)
}

func (c *counts) countChange(newlyCancelled bool) {
	c.changed++
	if newlyCancelled {
		c.cancelled++
	}
}

// revise stores the previous payload as a revision, applies the new content and
// flags the deadlines created from it for a lawyer's decision, never changing
// them here (#91).
func revise(ctx context.Context, p *models.Publication, item Raw, c *counts, now time.Time) error {
	newlyCancelled := item.IsCancelled() && !p.IsCancelled()
	c.countChange(newlyCancelled)

	return db.Transaction(ctx, func(ctx context.Context) error {
		return applyRevision(ctx, p, item, newlyCancelled, now)
	})
}

func applyRevision(ctx context.Context, p *models.Publication, item Raw, newlyCancelled bool, now time.Time) error {
	previousSHA, sealed := p.ContentSHA256, p.SealedContent != nil
	if err := keepRevision(ctx, p, sealed); err != nil {
		return err
	}
	if err := model.Update(ctx, p, revisedValues(ctx, p.FirmID, item, now)); err != nil {
		return err
	}
	// Plain or encrypted, as the linked case requires (#28); SyncSealing then
	// covers the new revision.
	content := contentOf(item)
	content.CaseNumber = RealCaseNumber(p)
	if err := WriteContent(ctx, p, content, sealed); err != nil {
		return err
	}

	return afterRevision(ctx, p, previousSHA, item, newlyCancelled)
}

// revisedValues are the columns a changed item rewrites.
func revisedValues(ctx context.Context, firmID int64, item Raw, now time.Time) db.Values {
	published, rule := publicationDate(ctx, firmID, item)

	return db.Values{
		"court_unit": item.CourtUnit, "communication_type": item.CommunicationType, "document_type": item.DocumentType,
		"procedural_class": item.ProceduralClass, "availability_date": item.AvailabilityDate, "publication_date": published,
		"publication_rule_version": rule, "content_sha256": item.ContentSHA256, "source_active": !item.IsCancelled(),
		"cancelled_on": item.CancelledOn, "cancellation_reason": item.CancellationReason, "last_seen_at": now,
	}
}

func keepRevision(ctx context.Context, p *models.Publication, sealed bool) error {
	previous := ContentOf(p).RawPayload
	rev := models.PublicationRevision{FirmID: p.FirmID, PublicationID: p.ID, ContentSHA256: p.ContentSHA256}
	if sealed {
		rev.RawPayload = db.JSON[map[string]any]{V: map[string]any{}}
		rev.SealedPayload = encrypted(previous)
	} else {
		rev.RawPayload = db.JSON[map[string]any]{V: previous}
	}

	return model.Create(ctx, &rev)
}

func afterRevision(ctx context.Context, p *models.Publication, previousSHA string, item Raw, newlyCancelled bool) error {
	if err := SyncSealing(ctx, p); err != nil {
		return err
	}
	action := "publication.revised"
	if newlyCancelled {
		action = "publication.cancelled"
	}
	if err := recordPublication(ctx, p, action, map[string]any{"source": p.Source}); err != nil {
		return err
	}
	_, err := FlagDerivedDeadlines(ctx, p, previousSHA, item.IsCancelled())

	return err
}

func linkLate(ctx context.Context, p *models.Publication, caseID int64, now time.Time) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		reason := models.MatchCNJNumber
		err := model.Update(ctx, p, db.Values{
			"legal_case_id": caseID, "match_reason": reason, "status": models.PublicationMatched, "last_seen_at": now,
		})
		if err != nil {
			return err
		}
		if err := SyncSealing(ctx, p); err != nil {
			return err
		}

		return recordPublication(ctx, p, "publication.matched", map[string]any{"legal_case_id": caseID, "match_reason": reason})
	})
}
