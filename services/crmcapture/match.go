package crmcapture

import (
	"context"
	"strings"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/brphone"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// matchResult is the contact a capture attaches to, or the unverified hit that
// only flags a duplicate.
type matchResult struct {
	PrimaryID          int64
	By                 MatchedBy
	PotentialDuplicate bool
	CandidateIDs       []int64
}

type candidateRow struct {
	ID              int64   `db:"id"`
	Email           *string `db:"email"`
	Phone           *string `db:"phone"`
	TaxDocument     *string `db:"tax_document_encrypted"`
	FinanceDocument *string `db:"finance_document_encrypted"`
}

const candidateColumns = `SELECT c.id, c.email, c.phone, c.tax_document_encrypted,
	fcd.document_encrypted AS finance_document_encrypted
	FROM contacts c
	LEFT JOIN finance_contact_documents fcd ON fcd.firm_id = c.firm_id AND fcd.contact_id = c.id`

const lastInteraction = `COALESCE((SELECT max(i.occurred_at) FROM contact_interactions i
	WHERE i.firm_id = c.firm_id AND i.contact_id = c.id), c.created_at)`

// openLeadsSQL is the manual channel's pool: open leads that never won.
const openLeadsSQL = candidateColumns + ` WHERE c.firm_id = ? AND c.anonymized_at IS NULL AND c.contact_type <> 'client'
	AND EXISTS (SELECT 1 FROM opportunities o WHERE o.firm_id = c.firm_id AND o.contact_id = c.id AND o.status = 'open')
	AND NOT EXISTS (SELECT 1 FROM opportunities o WHERE o.firm_id = c.firm_id AND o.contact_id = c.id AND o.status = 'won')
	ORDER BY ` + lastInteraction + ` DESC, c.id`

const anyContactSQL = candidateColumns + ` WHERE c.firm_id = ? AND c.anonymized_at IS NULL
	ORDER BY (c.contact_type = 'client') DESC, ` + lastInteraction + ` DESC, c.id`

// NormalizeEmail trims and lower-cases an address; empty is nil.
func NormalizeEmail(address string) (string, bool) {
	address = strings.ToLower(strings.TrimSpace(address))

	return address, address != ""
}

// NormalizeDocument keeps the digits of a CPF (11) or CNPJ (14).
func NormalizeDocument(raw string) (string, bool) {
	var digits strings.Builder
	for _, r := range raw {
		if r >= '0' && r <= '9' {
			digits.WriteRune(r)
		}
	}

	n := digits.Len()

	return digits.String(), n == 11 || n == 14
}

// findMatches looks for contacts of the firm by email, then phone, then
// document, never by name alone. A verified sender locks the primary contact.
func findMatches(ctx context.Context, firmID int64, s Sender, openLeadsOnly, verified bool) (*matchResult, error) {
	email, hasEmail := NormalizeEmail(s.Email)
	phone, hasPhone := brphone.Normalize(s.Phone)
	doc, hasDoc := NormalizeDocument(s.Document)
	if !hasEmail && !hasPhone && !hasDoc {
		return nil, nil
	}

	query := anyContactSQL
	if openLeadsOnly {
		query = openLeadsSQL
	}

	rows, err := db.Select[candidateRow](ctx, query, firmID)
	if err != nil {
		return nil, err
	}

	encrypter, err := crypt.From(ctx)
	if err != nil {
		return nil, err
	}

	by, ids := chooseMatch(rows, encrypter, email, phone, doc)
	if len(ids) == 0 {
		return nil, nil
	}

	return finishMatch(ctx, firmID, by, ids, verified)
}

func chooseMatch(rows []candidateRow, enc *crypt.Encrypter, email, phone, doc string) (MatchedBy, []int64) {
	var byEmail, byPhone, byDoc []int64
	for _, row := range rows {
		if email != "" && normalizedEmail(row.Email) == email {
			byEmail = append(byEmail, row.ID)
		}

		if phone != "" && normalizedPhone(row.Phone) == phone {
			byPhone = append(byPhone, row.ID)
		}

		if doc != "" && (documentOf(enc, row.TaxDocument) == doc || documentOf(enc, row.FinanceDocument) == doc) {
			byDoc = append(byDoc, row.ID)
		}
	}

	switch {
	case len(byEmail) > 0:
		return ByEmail, byEmail
	case len(byPhone) > 0:
		return ByPhone, byPhone
	}

	return ByDocument, byDoc
}

func normalizedEmail(address *string) string {
	if address == nil {
		return ""
	}

	normalized, _ := NormalizeEmail(*address)

	return normalized
}

func normalizedPhone(phone *string) string {
	if phone == nil {
		return ""
	}

	normalized, _ := brphone.Normalize(*phone)

	return normalized
}

// documentOf decrypts a stored document; an unreadable value matches nothing.
func documentOf(enc *crypt.Encrypter, payload *string) string {
	if payload == nil {
		return ""
	}

	var value crypt.Encrypted[string]
	if value.Decrypt(enc, *payload) != nil {
		return ""
	}

	doc, _ := NormalizeDocument(value.Value)

	return doc
}

// finishMatch decides the duplicate flag: an unverified sender, or several
// candidates on the winning identifier, only flag. A verified match locks the
// primary contact.
func finishMatch(ctx context.Context, firmID int64, by MatchedBy, ids []int64, verified bool) (*matchResult, error) {
	result := &matchResult{PrimaryID: ids[0], By: by, PotentialDuplicate: !verified || len(ids) > 1}
	if result.PotentialDuplicate {
		result.CandidateIDs = ids
	}

	if verified {
		if _, err := db.SelectOne[int64](ctx, "SELECT id FROM contacts WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, ids[0]); err != nil {
			return nil, httperr.NotFound()
		}
	}

	return result, nil
}
