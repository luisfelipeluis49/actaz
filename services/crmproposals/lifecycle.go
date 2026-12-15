package crmproposals

import (
	"context"
	"database/sql"
	"errors"
	"slices"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/event"

	"github.com/luisfelipeluis49/actaz/events"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/fees"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// CreateDraft creates version 1 or a revision draft from source inside a locked transaction.
func CreateDraft(ctx context.Context, firmID, opportunityID, actorID int64, terms ProposalTerms, source *models.Proposal) (int64, error) {
	seriesID, version, err := nextRevision(ctx, firmID, opportunityID, source)
	if err != nil {
		return 0, err
	}
	sealed, err := EncryptJSON(ctx, terms)
	if err != nil {
		return 0, err
	}
	id, err := db.SelectOne[int64](ctx, `INSERT INTO proposals (firm_id, opportunity_id, created_by, terms, series_id, version)
		VALUES (?, ?, ?, ?, ?, ?) RETURNING id`, firmID, opportunityID, actorID, sealed, seriesID, version)
	if err != nil {
		return 0, err
	}

	return id, logEvent(ctx, firmID, opportunityID, id, &actorID, models.ProposalCreated, map[string]any{"version": version})
}

func nextRevision(ctx context.Context, firmID, opportunityID int64, source *models.Proposal) (*int64, int32, error) {
	if source == nil {
		return nil, 1, nil
	}
	sid := source.ID
	if source.SeriesID != nil {
		sid = *source.SeriesID
	}
	latest, err := db.SelectOne[int64](ctx, `SELECT id FROM proposals WHERE firm_id = ? AND opportunity_id = ?
		AND COALESCE(series_id, id) = ? ORDER BY version DESC LIMIT 1`, firmID, opportunityID, sid)
	if err != nil && !errors.Is(err, sql.ErrNoRows) {
		return nil, 0, err
	}
	if source.Status == "draft" || err != nil || latest != source.ID {
		return nil, 0, httperr.Field("proposal", "Crie a revisão a partir da última versão emitida.")
	}

	return &sid, source.Version + 1, nil
}

// Issue transitions a draft proposal to sent, storing an immutable encrypted issuance snapshot.
func Issue(ctx context.Context, proposal models.Proposal, actorID int64, today date.Date, review Review, codes []string, terms ProposalTerms) error {
	if proposal.Status != "draft" || review.Assessment.Blocked() {
		return httperr.Field("proposal", "Resolva os bloqueios antes de registrar o envio.")
	}
	expected := warningCodes(review.Assessment.Findings)
	if !confirmationsMatch(codes, expected) {
		return httperr.Field("confirmations", "Confirme todos os avisos desta versão antes de registrar o envio.")
	}

	return persistIssuance(ctx, proposal, actorID, today, review, expected, terms)
}

func warningCodes(findings []fees.Finding) []string {
	out := []string{}
	for _, f := range findings {
		if f.Severity == fees.Warn {
			out = append(out, f.Code)
		}
	}

	return out
}

func confirmationsMatch(codes, expected []string) bool {
	if len(codes) != len(expected) {
		return false
	}
	for _, code := range expected {
		if !slices.Contains(codes, code) {
			return false
		}
	}

	return true
}

func persistIssuance(ctx context.Context, proposal models.Proposal, actorID int64, today date.Date, review Review, expected []string, terms ProposalTerms) error {
	until, err := ValidUntil(today, derefInt(terms.ValidityDays))
	if err != nil {
		return err
	}
	issuance, err := EncryptJSON(ctx, map[string]any{
		"review":       review,
		"confirmation": map[string]any{"user_id": actorID, "codes": expected, "recorded_at": date.Now(ctx).Unix()},
	})
	if err != nil {
		return err
	}
	if _, err := db.Exec(ctx, `UPDATE proposals SET status = 'sent', sent_on = ?, valid_until = ?, issuance = ?
		WHERE firm_id = ? AND opportunity_id = ? AND id = ? AND status = 'draft'`,
		today, until, issuance, proposal.FirmID, proposal.OpportunityID, proposal.ID); err != nil {
		return err
	}
	return logIssuanceEvents(ctx, proposal, actorID, expected)
}

func derefInt(v *int) int {
	if v == nil {
		return 0
	}
	return *v
}

func logIssuanceEvents(ctx context.Context, proposal models.Proposal, actorID int64, expected []string) error {
	meta := map[string]any{
		"proposal_id": proposal.ID, "opportunity_id": proposal.OpportunityID,
		"version": proposal.Version, "status": "sent", "warnings": expected,
	}
	if len(expected) > 0 {
		if err := logEvent(ctx, proposal.FirmID, proposal.OpportunityID, proposal.ID, &actorID, models.ProposalConfirmed, meta); err != nil {
			return err
		}
	}

	return logEvent(ctx, proposal.FirmID, proposal.OpportunityID, proposal.ID, &actorID, models.ProposalSent, meta)
}

// Expire marks overdue sent proposals on opportunityID as expired, logging once per row.
func Expire(ctx context.Context, firmID, opportunityID int64, today date.Date) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		ids, err := db.Select[int64](ctx, `UPDATE proposals SET status = 'expired', resolved_on = ?
			WHERE firm_id = ? AND opportunity_id = ? AND status = 'sent' AND valid_until < ? RETURNING id`,
			today, firmID, opportunityID, today)
		if err != nil {
			return err
		}
		return logExpiredProposals(ctx, firmID, opportunityID, ids)
	})
}

func logExpiredProposals(ctx context.Context, firmID, opportunityID int64, ids []int64) error {
	for _, id := range ids {
		if err := logEvent(ctx, firmID, opportunityID, id, nil, models.ProposalExpired, map[string]any{}); err != nil {
			return err
		}
	}
	return nil
}

// Resolve records client acceptance or rejection of a valid sent proposal.
func Resolve(ctx context.Context, proposal models.Proposal, actorID int64, today date.Date, accepted bool) error {
	status, kind := "rejected", models.ProposalRejected
	if accepted {
		status, kind = "accepted", models.ProposalAccepted
	}
	_, err := db.SelectOne[int64](ctx, `UPDATE proposals SET status = ?, resolved_on = ?
		WHERE firm_id = ? AND opportunity_id = ? AND id = ? AND status = 'sent' AND valid_until >= ? RETURNING id`,
		status, today, proposal.FirmID, proposal.OpportunityID, proposal.ID, today)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.Field("proposal", "Registre a resposta em uma proposta enviada e dentro da validade.")
	}
	if err != nil {
		return err
	}

	return logEvent(ctx, proposal.FirmID, proposal.OpportunityID, proposal.ID, &actorID, kind, map[string]any{})
}

func logEvent(ctx context.Context, firmID, opportunityID, proposalID int64, actor *int64, kind models.ProposalEventKind, metadata map[string]any) error {
	if _, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: actor, Action: kind.Action(), SubjectType: "Proposal", SubjectID: &proposalID, Metadata: metadata,
	}); err != nil {
		return err
	}

	return event.Dispatch(ctx, events.ProposalChanged{
		FirmID: firmID, OpportunityID: opportunityID, ProposalID: proposalID, ActorUserID: actor, Kind: kind,
	})
}
