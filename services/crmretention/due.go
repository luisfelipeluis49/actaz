// Package crmretention computes the LGPD retention due date shown on the CRM
// contact detail page (rule 4, Civil Code art. 132 §3º).
package crmretention

import (
	"context"
	"database/sql"
	"errors"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
)

// Due is the retention basis and earliest scheduled anonymization date.
type Due struct {
	Basis string    `json:"basis"`
	On    date.Date `json:"on"`
}

type stateRow struct {
	Anonymized            bool       `db:"anonymized"`
	Client                bool       `db:"client"`
	Open                  bool       `db:"open"`
	LostOn                *date.Date `db:"lost_on"`
	LastActivity          *date.Date `db:"last_activity"`
	ClosedOn              *date.Date `db:"closed_on"`
	Linked                bool       `db:"linked"`
	ClientFundOutstanding bool       `db:"client_fund_balance_outstanding"`
	FinanceObligationLive bool       `db:"finance_obligation_live"`
	FinanceRetentionUntil *date.Date `db:"finance_retention_until"`
}

const retentionMonths = 6

const dueStateSQL = `SELECT c.anonymized_at IS NOT NULL AS anonymized,
	(c.contact_type = 'client' OR COALESCE(o.won, false)) AS client,
	COALESCE(o.open, false) AS open, o.lost_on,
	GREATEST((c.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date, i.last_on) AS last_activity,
	l.closed_on,
	(l.linked OR EXISTS (SELECT 1 FROM domicilio_clients d WHERE d.firm_id = c.firm_id AND d.contact_id = c.id)) AS linked,
	(COALESCE((SELECT sum(r.gross_cents) FROM client_fund_receipts r
		WHERE r.firm_id = c.firm_id AND r.contact_id = c.id
		  AND NOT EXISTS (SELECT 1 FROM client_fund_receipt_reversals rr WHERE rr.firm_id = r.firm_id AND rr.receipt_id = r.id)), 0)
	 - COALESCE((SELECT sum(i.gross_cents) FROM client_fund_statement_items i
		JOIN client_fund_statements s ON s.firm_id = i.firm_id AND s.id = i.statement_id
		WHERE s.firm_id = c.firm_id AND s.contact_id = c.id
		  AND NOT EXISTS (SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id = s.firm_id AND sr.statement_id = s.id)), 0)) <> 0 AS client_fund_balance_outstanding,
	(EXISTS (SELECT 1 FROM finance_titles t JOIN finance_title_links tl ON tl.firm_id = t.firm_id AND tl.title_id = t.id
		LEFT JOIN legal_cases title_case ON title_case.firm_id = tl.firm_id AND title_case.id = tl.legal_case_id
		WHERE tl.firm_id = c.firm_id AND (tl.contact_id = c.id OR title_case.contact_id = c.id) AND t.status IN ('aberto', 'parcial'))
	 OR EXISTS (SELECT 1 FROM finance_charges ch JOIN finance_title_links tl ON tl.firm_id = ch.firm_id AND tl.title_id = ch.title_id
		LEFT JOIN legal_cases charge_case ON charge_case.firm_id = tl.firm_id AND charge_case.id = tl.legal_case_id
		WHERE tl.firm_id = c.firm_id AND (tl.contact_id = c.id OR charge_case.contact_id = c.id)
		  AND ch.status NOT IN ('recebido', 'cancelado', 'refundado', 'pago_apos_cancelamento', 'pago_simulado'))
	 OR EXISTS (SELECT 1 FROM case_fee_events e JOIN legal_cases lc ON lc.firm_id = e.firm_id AND lc.id = e.legal_case_id
		WHERE e.firm_id = c.firm_id AND (e.client_contact_id = c.id OR lc.contact_id = c.id OR e.opposing_contact_id = c.id)
		  AND e.stage NOT IN ('receita_realizada', 'cancelado'))) AS finance_obligation_live,
	finance_document_retention_until(c.firm_id, c.id, NULL) AS finance_retention_until
FROM contacts c
CROSS JOIN LATERAL (
	SELECT bool_or(status = 'won') AS won, bool_or(status = 'open') AS open,
	       max((lost_at AT TIME ZONE 'America/Sao_Paulo')::date) AS lost_on
	FROM opportunities WHERE firm_id = c.firm_id AND contact_id = c.id
) o
CROSS JOIN LATERAL (
	SELECT max((occurred_at AT TIME ZONE 'America/Sao_Paulo')::date) AS last_on
	FROM contact_interactions WHERE firm_id = c.firm_id AND contact_id = c.id
) i
CROSS JOIN LATERAL (
	SELECT count(*) > 0 AS linked,
	       CASE WHEN bool_and(status IN ('closed', 'archived') AND closed_on IS NOT NULL) THEN max(closed_on) END AS closed_on
	FROM legal_cases WHERE firm_id = c.firm_id AND contact_id = c.id
) l
WHERE c.firm_id = ? AND c.id = ?`

// ForContact returns the retention basis and scheduled date for a contact, or nil when
// retention is open-ended or blocked by an active obligation.
func ForContact(ctx context.Context, firmID, contactID int64) (*Due, error) {
	row, err := db.SelectOne[stateRow](ctx, dueStateSQL, firmID, contactID)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}

	return computeDue(row), nil
}

// IsClient reports whether contact is a client or has a won opportunity.
func IsClient(ctx context.Context, firmID, contactID int64) (bool, error) {
	return db.SelectOne[bool](ctx, `SELECT EXISTS (
		SELECT 1 FROM contacts WHERE firm_id = ? AND id = ? AND (
			contact_type = 'client' OR EXISTS (
				SELECT 1 FROM opportunities WHERE firm_id = contacts.firm_id AND contact_id = contacts.id AND status = 'won'
			)
		)
	)`, firmID, contactID)
}

func computeDue(s stateRow) *Due {
	if s.Anonymized || s.FinanceObligationLive || s.ClientFundOutstanding {
		return nil
	}
	basis, defaultOn, ok := basePeriod(s)
	if !ok {
		return nil
	}
	on := defaultOn
	if s.FinanceRetentionUntil != nil && s.FinanceRetentionUntil.After(on) {
		on = *s.FinanceRetentionUntil
	}

	return &Due{Basis: basis, On: on}
}

func basePeriod(s stateRow) (string, date.Date, bool) {
	switch {
	case s.Client:
		if s.Open || s.ClosedOn == nil || s.FinanceRetentionUntil == nil {
			return "", date.Date{}, false
		}
		return "client_closed", *s.FinanceRetentionUntil, true
	case s.Linked:
		return "", date.Date{}, false
	case s.Open:
		if s.LastActivity == nil {
			return "", date.Date{}, false
		}
		return "no_reply", AddMonthsCC132(*s.LastActivity, retentionMonths), true
	case s.LostOn != nil:
		return "lost_lead", AddMonthsCC132(*s.LostOn, retentionMonths), true
	default:
		return "", date.Date{}, false
	}
}

// AddMonthsCC132 shifts d by months under Civil Code art. 132 §3º: same day
// number, or the next day when the target month lacks it.
func AddMonthsCC132(d date.Date, months int) date.Date {
	total := d.Year*12 + int(d.Month) - 1 + months
	year := total / 12
	rem := total % 12
	if rem < 0 {
		year--
		rem += 12
	}
	month := time.Month(rem + 1)
	lastDay := time.Date(year, month+1, 0, 0, 0, 0, 0, time.UTC).Day()
	if d.Day <= lastDay {
		return date.Date{Year: year, Month: month, Day: d.Day}
	}

	return date.Date{Year: year, Month: month, Day: lastDay}.AddDays(1)
}

// AddYearsCC132 shifts d by years under Civil Code art. 132 §3º.
func AddYearsCC132(d date.Date, years int) date.Date {
	return AddMonthsCC132(d, years*12)
}
