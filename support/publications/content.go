package publications

import (
	"context"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

// PurgeIndex removes a publication from the search index (RAG, AGENTS #288)
// when it is sealed or dismissed. The agents module replaces it; until then
// there is no index to purge.
var PurgeIndex = func(ctx context.Context, firmID, publicationID int64) error { return nil }

func init() {
	legalcase.OnSealChange(ResealForCase)
}

// ContentOf is the real content, decrypted when sealed.
func ContentOf(p *models.Publication) models.PublicationContent {
	if p.SealedContent != nil {
		return p.SealedContent.Value
	}

	return models.PublicationContent{
		RawText: p.RawText, RawPayload: p.RawPayload.V, CaseNumber: p.CaseNumber, SourceURL: p.SourceURL, SourceHash: p.SourceHash,
	}
}

// RealCaseNumber is the CNJ number, decrypted when sealed.
func RealCaseNumber(p *models.Publication) *string {
	if p.SealedContent != nil {
		return p.SealedContent.Value.CaseNumber
	}

	return p.CaseNumber
}

// WriteContent stores the content in the plain columns, or encrypted with empty
// placeholders when sealed.
func WriteContent(ctx context.Context, p *models.Publication, content models.PublicationContent, sealed bool) error {
	values := db.Values{"sealed_content": nil}
	if sealed {
		values["raw_text"], values["raw_payload"] = "", db.JSON[map[string]any]{V: map[string]any{}}
		values["case_number"], values["source_url"], values["source_hash"] = nil, nil, nil
		values["sealed_content"] = content
	} else {
		values["raw_text"], values["raw_payload"] = content.RawText, db.JSON[map[string]any]{V: content.RawPayload}
		values["case_number"], values["source_url"], values["source_hash"] = content.CaseNumber, content.SourceURL, content.SourceHash
	}

	return model.Update(ctx, p, values)
}

// CaseIsSealed tells whether the firm case with this id is sealed, so a new row
// can be written encrypted from the start.
func CaseIsSealed(ctx context.Context, firmID int64, caseID *int64) (bool, error) {
	if caseID == nil {
		return false, nil
	}
	rows, err := db.Select[struct {
		Sealed bool `db:"is_sealed"`
	}](ctx, "SELECT is_sealed FROM legal_cases WHERE id = ? AND firm_id = ?", *caseID, firmID)

	return len(rows) > 0 && rows[0].Sealed, err
}

// SyncSealing encrypts or decrypts the publication (and its revisions) to match
// its linked case's sealing. Call it after the content or the link changes.
func SyncSealing(ctx context.Context, p *models.Publication) error {
	sealed, err := CaseIsSealed(ctx, p.FirmID, p.LegalCaseID)
	if err != nil {
		return err
	}
	if sealed != (p.SealedContent != nil) {
		if err := WriteContent(ctx, p, ContentOf(p), sealed); err != nil {
			return err
		}
	}
	if sealed {
		if err := PurgeIndex(ctx, p.FirmID, p.ID); err != nil {
			return err
		}
	}

	return syncRevisions(ctx, p.FirmID, p.ID, sealed)
}

// ResealForCase re-encrypts (or decrypts) every publication of a case after it
// is sealed, unsealed or its key rotated. It is a seal hook.
func ResealForCase(ctx context.Context, firmID, caseID int64, sealed bool) error {
	rows, err := model.Query[models.Publication]().WhereEq("firm_id", firmID).WhereEq("legal_case_id", caseID).Get(ctx)
	if err != nil {
		return err
	}
	for i := range rows {
		if err := WriteContent(ctx, &rows[i], ContentOf(&rows[i]), sealed); err != nil {
			return err
		}
		if err := syncRevisions(ctx, firmID, rows[i].ID, sealed); err != nil {
			return err
		}
	}

	return nil
}

// PayloadOf is a revision's payload, decrypted when sealed.
func PayloadOf(r *models.PublicationRevision) map[string]any {
	if r.SealedPayload != nil {
		return r.SealedPayload.Value
	}

	return r.RawPayload.V
}

// syncRevisions rewrites one publication's revisions encrypted or plain
// (re-encrypting with the current key).
func syncRevisions(ctx context.Context, firmID, publicationID int64, sealed bool) error {
	rows, err := model.Query[models.PublicationRevision]().WhereEq("firm_id", firmID).WhereEq("publication_id", publicationID).Get(ctx)
	if err != nil {
		return err
	}
	for i := range rows {
		if err := writeRevision(ctx, &rows[i], sealed); err != nil {
			return err
		}
	}

	return nil
}

func writeRevision(ctx context.Context, r *models.PublicationRevision, sealed bool) error {
	payload := PayloadOf(r)
	switch {
	case sealed:
		return model.Update(ctx, r, db.Values{"raw_payload": db.JSON[map[string]any]{V: map[string]any{}}, "sealed_payload": payload})
	case r.SealedPayload != nil:
		return model.Update(ctx, r, db.Values{"raw_payload": db.JSON[map[string]any]{V: payload}, "sealed_payload": nil})
	}

	return nil
}
