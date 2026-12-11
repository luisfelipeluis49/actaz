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
	want := wanted(s)
	if want.empty() {
		return nil, nil
	}

	by, ids, err := lookup(ctx, firmID, want, openLeadsOnly)
	if err != nil {
		return nil, err
	}

	if len(ids) == 0 {
		return nil, nil
	}

	return finishMatch(ctx, firmID, by, ids, verified)
}

func lookup(ctx context.Context, firmID int64, want identifiers, openLeadsOnly bool) (MatchedBy, []int64, error) {
	rows, err := candidates(ctx, firmID, openLeadsOnly)
	if err != nil {
		return "", nil, err
	}

	encrypter, err := crypt.From(ctx)
	if err != nil {
		return "", nil, err
	}

	by, ids := chooseMatch(rows, encrypter, want)

	return by, ids, nil
}

// identifiers are the normalized values a sender can match on.
type identifiers struct{ email, phone, doc string }

func (i identifiers) empty() bool { return i.email == "" && i.phone == "" && i.doc == "" }

func wanted(s Sender) identifiers {
	email, _ := NormalizeEmail(s.Email)
	phone, _ := brphone.Normalize(s.Phone)
	doc, _ := NormalizeDocument(s.Document)

	return identifiers{email, phone, doc}
}

func candidates(ctx context.Context, firmID int64, openLeadsOnly bool) ([]candidateRow, error) {
	if openLeadsOnly {
		return db.Select[candidateRow](ctx, openLeadsSQL, firmID)
	}

	return db.Select[candidateRow](ctx, anyContactSQL, firmID)
}

// chooseMatch picks the first identifier, in priority order, that matched.
func chooseMatch(rows []candidateRow, enc *crypt.Encrypter, want identifiers) (MatchedBy, []int64) {
	var byEmail, byPhone, byDoc []int64
	for _, row := range rows {
		byEmail = appendIf(byEmail, want.email != "" && normalizedEmail(row.Email) == want.email, row.ID)
		byPhone = appendIf(byPhone, want.phone != "" && normalizedPhone(row.Phone) == want.phone, row.ID)
		byDoc = appendIf(byDoc, want.doc != "" && row.hasDocument(enc, want.doc), row.ID)
	}

	switch {
	case len(byEmail) > 0:
		return ByEmail, byEmail
	case len(byPhone) > 0:
		return ByPhone, byPhone
	}

	return ByDocument, byDoc
}

func appendIf(ids []int64, ok bool, id int64) []int64 {
	if ok {
		return append(ids, id)
	}

	return ids
}

func (c candidateRow) hasDocument(enc *crypt.Encrypter, doc string) bool {
	return documentOf(enc, c.TaxDocument) == doc || documentOf(enc, c.FinanceDocument) == doc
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
