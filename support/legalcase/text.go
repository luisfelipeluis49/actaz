package legalcase

import (
	"context"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/cnj"
	"github.com/luisfelipeluis49/actaz/support/sealed"
)

// TextOf is the real free text of a case: decrypted for a sealed case, the plain
// columns otherwise. Call it only for a case the member may see.
func TextOf(c *models.LegalCase) models.CaseText {
	if c.IsSealed && c.SealedText != nil {
		return c.SealedText.Value
	}

	return models.CaseText{
		Title: c.Title, CaseNumber: c.CaseNumber, Subject: c.Subject, OpposingParty: c.OpposingParty, Description: c.Description,
	}
}

// Stored is what to write into the case columns for a text: plain for an
// ordinary case, a placeholder plus the ciphertext source when sealed.
type Stored struct {
	Title           string
	CaseNumber      *string
	Subject         *string
	OpposingParty   *string
	Description     *string
	SealedText      *models.CaseText
	CaseNumberIndex *string
}

// StoredText prepares text for writing. The blind index of the CNJ number is set
// for every numbered case, sealed or not, so a sealed case can be found by its
// number without its number being stored in the clear.
func StoredText(ctx context.Context, firmID int64, text models.CaseText, sealedCase bool) (Stored, error) {
	index, err := cnjIndex(ctx, firmID, text.CaseNumber)
	if err != nil {
		return Stored{}, err
	}
	if !sealedCase {
		return Stored{
			Title: text.Title, CaseNumber: text.CaseNumber, Subject: text.Subject, OpposingParty: text.OpposingParty,
			Description: text.Description, CaseNumberIndex: index,
		}, nil
	}

	return Stored{Title: models.SealedTitle, SealedText: &text, CaseNumberIndex: index}, nil
}

// cnjIndex is the keyed index of a valid CNJ number, nil for none or an
// unparsable one.
func cnjIndex(ctx context.Context, firmID int64, number *string) (*string, error) {
	if number == nil {
		return nil, nil
	}
	parsed, err := cnj.Parse(*number)
	if err != nil {
		return nil, nil //nolint:nilerr // an unparsable number is simply not indexed, as in Rust
	}
	index, err := sealed.IndexOf(ctx, sealed.LabelCNJ, firmID, parsed.String())
	if err != nil {
		return nil, err
	}

	return &index, nil
}
