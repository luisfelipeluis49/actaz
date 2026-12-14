package publications

import (
	"context"
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

const subjectType = "Publication"

// counts are one query's audit numbers.
type counts struct{ seen, kept, added, changed, cancelled int }

func (c *counts) countNew(item Raw) {
	c.kept++
	c.added++
	if item.IsCancelled() {
		c.cancelled++
	}
}

// store keeps an item that matches the firm, idempotently: a known item is
// refreshed, an unknown one is inserted only if it matches a case or an OAB pair
// (LGPD Art. 6º III: everything else is dropped in memory).
func store(ctx context.Context, source string, firmID int64, m *matcher, item Raw, c *counts) error {
	existing, err := existingOf(ctx, source, firmID, item)
	if err != nil {
		return err
	}
	if len(existing) > 0 {
		c.kept++

		return refresh(ctx, &existing[0], m, item, c)
	}
	found, err := m.find(ctx, item)
	if err != nil || found == nil {
		return err
	}
	c.countNew(item)

	return insert(ctx, source, firmID, found, m, item)
}

func existingOf(ctx context.Context, source string, firmID int64, item Raw) ([]models.Publication, error) {
	return model.Query[models.Publication]().WhereEq("firm_id", firmID).WhereEq("source", source).
		WhereEq("source_id", item.SourceID).Limit(1).Get(ctx)
}

func insert(ctx context.Context, source string, firmID int64, found *match, m *matcher, item Raw) error {
	row := newRow(ctx, source, firmID, item)
	applyMatch(&row, found, m, item)
	if err := persist(ctx, &row, item); err != nil {
		return err
	}

	return recordPublication(ctx, &row, "publication.imported", map[string]any{
		"source": source, "match_reason": *row.MatchReason, "legal_case_id": row.LegalCaseID, "cancelled": item.IsCancelled(),
	})
}

// persist writes the row with its content. A sealed case's publication is
// encrypted before its first write, so no plaintext row ever exists (#28).
func persist(ctx context.Context, row *models.Publication, item Raw) error {
	sealed, err := CaseIsSealed(ctx, row.FirmID, row.LegalCaseID)
	if err != nil {
		return err
	}
	applyContent(row, contentOf(item), sealed)
	if err := model.Create(ctx, row); err != nil {
		return err
	}

	return SyncSealing(ctx, row)
}

// newRow is the publication's source columns, before matching and content.
func newRow(ctx context.Context, source string, firmID int64, item Raw) models.Publication {
	now := time.Now().UTC()
	row := models.Publication{
		FirmID: firmID, Source: source, SourceID: item.SourceID, Tribunal: item.Tribunal, CourtUnit: item.CourtUnit,
		CourtUnitSourceID: item.CourtUnitSourceID, CommunicationType: item.CommunicationType, DocumentType: item.DocumentType,
		ProceduralClass: item.ProceduralClass, Medium: item.Medium, AvailabilityDate: item.AvailabilityDate,
		ContentSHA256: item.ContentSHA256, SourceActive: !item.IsCancelled(), CancelledOn: item.CancelledOn,
		CancellationReason: item.CancellationReason, FirstSeenAt: now, LastSeenAt: now,
	}
	row.PublicationDate, row.PublicationRuleVersion = publicationDate(ctx, firmID, item)

	return row
}

// applyMatch sets the link, the reason, the status and the suggested member.
func applyMatch(row *models.Publication, found *match, m *matcher, item Raw) {
	reason := models.MatchOAB
	row.Status, row.SuggestedUserID = models.PublicationUnmatched, found.userID
	if found.caseID != nil {
		reason, row.Status = models.MatchCNJNumber, models.PublicationMatched
		row.LegalCaseID, row.SuggestedUserID = found.caseID, m.suggestedUser(item)
	}
	row.MatchReason = &reason
}

// applyContent writes the content plain, or encrypted with empty placeholders.
func applyContent(row *models.Publication, content models.PublicationContent, sealed bool) {
	if sealed {
		row.RawPayload = db.JSON[map[string]any]{V: map[string]any{}}
		row.SealedContent = encrypted(content)

		return
	}
	row.RawText, row.RawPayload = content.RawText, db.JSON[map[string]any]{V: content.RawPayload}
	row.CaseNumber, row.SourceURL, row.SourceHash = content.CaseNumber, content.SourceURL, content.SourceHash
}

func contentOf(item Raw) models.PublicationContent {
	return models.PublicationContent{
		RawText: item.Text, RawPayload: item.Payload, CaseNumber: item.CaseNumber, SourceURL: item.SourceURL, SourceHash: item.SourceHash,
	}
}

func recordPublication(ctx context.Context, p *models.Publication, action string, metadata map[string]any) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &p.FirmID, Action: action, SubjectType: subjectType, SubjectID: &p.ID, Metadata: metadata,
	})

	return err
}

// publicationDate is the date the item counts as published via the deadline
// engine (CPC Art. 224 §2º; Lei 11.419/2006 Art. 4º §3º: "o primeiro dia útil
// seguinte ao da disponibilização"), with the court from the CNJ number, never
// computed by hand. It uses the firm's per-court calendar (#25), so local
// holidays and suspensions move the date too.
func publicationDate(ctx context.Context, firmID int64, item Raw) (*date.Date, *string) {
	req := deadlines.Request{
		Kind: deadlines.Procedural, TriggerKind: deadlines.Availability, TriggerDate: item.AvailabilityDate,
		Length: 1, Unit: deadlines.BusinessDays, Court: courtOf(item),
	}
	calc, err := deadlinecalc.CalculateOrInvalid(ctx, firmID, req)
	if err != nil {
		return nil, nil //nolint:nilerr // the date is a convenience; the item is still stored
	}

	return calc.PublicationDate, &calc.RuleVersion
}

func courtOf(item Raw) courtref.Ref {
	if item.CaseNumber == nil {
		return courtref.Ref{}
	}
	ref, _ := courtref.Parse(*item.CaseNumber)

	return ref
}

func encrypted[T any](v T) *crypt.Encrypted[T] {
	e := crypt.NewEncrypted(v)

	return &e
}
