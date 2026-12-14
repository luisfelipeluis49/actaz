// Package publications is the publication sources and the sealed-content rules
// of the court communications inbox (ADR 0013, docs/domain/publications.md).
//
// A source answers targeted queries, by (OAB number, state) or by CNJ number,
// with items normalised into RawPublication. Matching, storage and deadlines
// live elsewhere; sources never touch the database.
package publications

import (
	"context"
	"fmt"
	"strings"

	"go.laravel.com/date"
)

// Query kinds, as stored in the import audit rows.
const (
	QueryByOAB        = "oab"
	QueryByCaseNumber = "case_number"
)

// Query is one targeted query over an availability-date range (inclusive).
type Query struct {
	// Number is the normalised OAB number and State one of the 27 sections;
	// Digits are the 20 digits of a CNJ number. A query sets one of the pairs.
	Number, State, Digits string
	From, To              date.Date
}

// Kind is the audit label of the query.
func (q Query) Kind() string {
	if q.Digits != "" {
		return QueryByCaseNumber
	}

	return QueryByOAB
}

// RedactedKey identifies the query in audit rows without storing the full OAB
// or CNJ number.
func (q Query) RedactedKey() string {
	if q.Digits == "" {
		return q.State + "/…" + tail(q.Number, 2)
	}
	court := ""
	if len(q.Digits) >= 16 {
		jtr := q.Digits[13:16]
		court = jtr[:1] + "." + jtr[1:]
	}

	return court + "/…" + tail(q.Digits, 4)
}

func tail(value string, n int) string {
	if len(value) <= n {
		return value
	}

	return value[len(value)-n:]
}

// RecipientLawyer is a lawyer listed as a recipient of a communication.
type RecipientLawyer struct {
	Name string
	// Number is the normalised OAB number and State the normalised section;
	// empty when unreadable.
	Number, State string
}

// Raw is a source item, normalised. Payload keeps the item verbatim.
type Raw struct {
	SourceID           string
	SourceHash         *string
	SourceURL          *string
	Tribunal           string
	CourtUnit          *string
	CourtUnitSourceID  *string
	CaseNumber         *string // CNJ number in the Res. CNJ 65/2008 mask
	CommunicationType  *string
	DocumentType       *string
	ProceduralClass    *string
	Medium             *string
	AvailabilityDate   date.Date
	Text               string // tribunal-supplied HTML, verbatim
	Active             bool
	CancelledOn        *date.Date
	CancellationReason *string
	Lawyers            []RecipientLawyer
	// ContentSHA256 covers the content fields only, so bookkeeping fields such
	// as updated_at never create revisions.
	ContentSHA256 string
	Payload       map[string]any
}

// IsCancelled tells whether the source withdrew the item.
func (r Raw) IsCancelled() bool {
	return !r.Active || r.CancelledOn != nil || r.CancellationReason != nil
}

// CaseDigits are the 20 CNJ digits, for matching.
func (r Raw) CaseDigits() string {
	if r.CaseNumber == nil {
		return ""
	}

	return strings.Map(func(c rune) rune {
		if c >= '0' && c <= '9' {
			return c
		}

		return -1
	}, *r.CaseNumber)
}

// Fetched is what one query returned, with what the audit row needs.
type Fetched struct {
	Items      []Raw
	HTTPStatus *int
	Requests   int
}

// SourceError is a failed fetch. It deliberately holds no URL and no response
// body: both can carry OAB numbers, CNJ numbers and publication text, which
// must never reach logs or error reports (LGPD; AGENTS.md rule 3).
type SourceError struct {
	QueryKind  string
	HTTPStatus *int
	Reason     string
}

func (e *SourceError) Error() string {
	if e.HTTPStatus != nil {
		return fmt.Sprintf("%s query failed: %s (HTTP %d)", e.QueryKind, e.Reason, *e.HTTPStatus)
	}

	return fmt.Sprintf("%s query failed: %s", e.QueryKind, e.Reason)
}

// Source answers queries; Key is the value stored in `publications.source`.
type Source interface {
	Key() string
	Fetch(ctx context.Context, q Query) (Fetched, error)
}
