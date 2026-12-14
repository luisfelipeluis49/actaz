// Package crmdedupe implements firm-scoped contact merging (ADR 0031), moving
// intake evidence, opportunities, consents, interactions, channel capture
// entries, portal access and WhatsApp threads into the surviving contact.
package crmdedupe

import (
	"context"
	"database/sql"
	"errors"
	"strings"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmfollowups"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/services/crmretention"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// Merge relocates sourceID's eligible records into targetID inside one
// serialized transaction and removes sourceID.
func Merge(ctx context.Context, actorUserID, firmID, sourceID, targetID int64) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		return mergeInTx(ctx, actorUserID, firmID, sourceID, targetID)
	})
}

func mergeInTx(ctx context.Context, actorUserID, firmID, sourceID, targetID int64) error {
	if err := crmfunnel.LockFunnel(ctx, firmID); err != nil {
		return err
	}
	if err := validateMergePair(ctx, firmID, sourceID, targetID); err != nil {
		return err
	}
	if err := lockMergeRelations(ctx, firmID, sourceID, targetID); err != nil {
		return err
	}
	moved, err := relocateAll(ctx, firmID, sourceID, targetID)
	if err != nil {
		return err
	}

	return finishMerge(ctx, actorUserID, firmID, sourceID, targetID, moved)
}

func validateMergePair(ctx context.Context, firmID, sourceID, targetID int64) error {
	source, target, err := lockTwoContacts(ctx, firmID, sourceID, targetID)
	if err != nil {
		return err
	}
	if sourceID == targetID || source.AnonymizedAt != nil || target.AnonymizedAt != nil {
		return httperr.Field("target_contact_id", "Selecione outro contato que não esteja anonimizado.")
	}
	if err := checkFinanceBlockers(ctx, firmID, sourceID); err != nil {
		return err
	}

	return checkClientDirection(ctx, firmID, sourceID, targetID)
}

func lockTwoContacts(ctx context.Context, firmID, sourceID, targetID int64) (models.Contact, models.Contact, error) {
	if _, err := db.Select[int64](ctx, "SELECT id FROM contacts WHERE firm_id = ? AND id IN (?, ?) ORDER BY id FOR UPDATE",
		firmID, sourceID, targetID); err != nil {
		return models.Contact{}, models.Contact{}, err
	}
	source, err := findContact(ctx, firmID, sourceID)
	if err != nil {
		return models.Contact{}, models.Contact{}, err
	}
	target, err := findContact(ctx, firmID, targetID)

	return source, target, err
}

func findContact(ctx context.Context, firmID, id int64) (models.Contact, error) {
	c, err := model.Query[models.Contact]().WhereEq("firm_id", firmID).WhereEq("id", id).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.Contact{}, httperr.NotFound()
	}

	return c, err
}

type blockerRow struct {
	Invoices    bool `db:"invoices"`
	Agreements  bool `db:"agreements"`
	Events      bool `db:"events"`
	Obligations bool `db:"obligations"`
}

const blockersSQL = `SELECT
	EXISTS(SELECT 1 FROM invoices WHERE firm_id = ? AND client_contact_id = ?) AS invoices,
	EXISTS(SELECT 1 FROM case_fee_agreements a LEFT JOIN legal_cases lc ON lc.firm_id = a.firm_id AND lc.id = a.legal_case_id
		WHERE a.firm_id = ? AND (a.client_contact_id = ? OR lc.contact_id = ?)) AS agreements,
	EXISTS(SELECT 1 FROM case_fee_events e LEFT JOIN legal_cases lc ON lc.firm_id = e.firm_id AND lc.id = e.legal_case_id
		WHERE e.firm_id = ? AND (e.client_contact_id = ? OR e.opposing_contact_id = ? OR lc.contact_id = ?)) AS events,
	EXISTS(SELECT 1 FROM case_fee_reciprocal_obligations r JOIN case_fee_events e ON e.firm_id = r.firm_id AND e.id = r.event_id
		WHERE r.firm_id = ? AND (r.client_contact_id = ? OR e.client_contact_id = ? OR e.opposing_contact_id = ?)) AS obligations`

func checkFinanceBlockers(ctx context.Context, firmID, sourceID int64) error {
	row, err := db.SelectOne[blockerRow](ctx, blockersSQL,
		firmID, sourceID, firmID, sourceID, sourceID, firmID, sourceID, sourceID, sourceID, firmID, sourceID, sourceID, sourceID)
	if err != nil {
		return err
	}
	kinds := collectBlockerKinds(row)
	if len(kinds) > 0 {
		return httperr.Field("target_contact_id", "Não é possível mesclar o contato enquanto houver: "+strings.Join(kinds, ", ")+".")
	}

	return nil
}

func collectBlockerKinds(row blockerRow) []string {
	var kinds []string
	if row.Invoices {
		kinds = append(kinds, "faturas")
	}
	if row.Agreements {
		kinds = append(kinds, "acordos de honorários")
	}
	if row.Events {
		kinds = append(kinds, "eventos de honorários")
	}
	if row.Obligations {
		kinds = append(kinds, "obrigações recíprocas")
	}

	return kinds
}

func checkClientDirection(ctx context.Context, firmID, sourceID, targetID int64) error {
	sourceClient, err := crmretention.IsClient(ctx, firmID, sourceID)
	if err != nil || !sourceClient {
		return err
	}
	targetClient, err := crmretention.IsClient(ctx, firmID, targetID)
	if err != nil {
		return err
	}
	if !targetClient {
		return httperr.Field("target_contact_id", "Mescle o lead no cliente, não o contrário.")
	}

	return nil
}

func lockMergeRelations(ctx context.Context, firmID, sourceID, targetID int64) error {
	if _, err := db.Select[int64](ctx, "SELECT id FROM opportunities WHERE firm_id = ? AND contact_id IN (?, ?) ORDER BY id FOR UPDATE",
		firmID, sourceID, targetID); err != nil {
		return err
	}
	locked, err := db.SelectOne[bool](ctx, `SELECT count(*) = (SELECT count(*) FROM legal_cases WHERE firm_id = ? AND contact_id IN (?, ?))
		FROM (SELECT id FROM legal_cases WHERE firm_id = ? AND contact_id IN (?, ?) ORDER BY id FOR SHARE SKIP LOCKED) locked`,
		firmID, sourceID, targetID, firmID, sourceID, targetID)
	if err != nil {
		return err
	}
	if !locked {
		return httperr.Field("target_contact_id", "Há um processo em edição. Tente mesclar os contatos novamente.")
	}

	return nil
}

func finishMerge(ctx context.Context, actorUserID, firmID, sourceID, targetID int64, moved map[string]int64) error {
	if err := mergeContactFieldsAndDelete(ctx, firmID, sourceID, targetID); err != nil {
		return err
	}
	if err := cancelDuplicateSeriesFollowUps(ctx, actorUserID, firmID, targetID); err != nil {
		return err
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: "crm.contact.merged", SubjectType: "contact", SubjectID: &targetID,
		Metadata: map[string]any{"source_contact_id": sourceID, "target_contact_id": targetID, "moved": moved},
	})

	return err
}

func mergeContactFieldsAndDelete(ctx context.Context, firmID, sourceID, targetID int64) error {
	if _, err := db.Exec(ctx, `UPDATE contacts t SET
		email = COALESCE(t.email, s.email), phone = COALESCE(t.phone, s.phone),
		subject = COALESCE(t.subject, s.subject), description = COALESCE(t.description, s.description),
		legal_basis = COALESCE(t.legal_basis, s.legal_basis),
		privacy_acknowledged_at = COALESCE(t.privacy_acknowledged_at, s.privacy_acknowledged_at), updated_at = now()
		FROM contacts s WHERE s.firm_id = ? AND s.id = ? AND t.firm_id = s.firm_id AND t.id = ?`,
		firmID, sourceID, targetID); err != nil {
		return err
	}
	_, err := db.Exec(ctx, "DELETE FROM contacts WHERE firm_id = ? AND id = ?", firmID, sourceID)

	return err
}

func cancelDuplicateSeriesFollowUps(ctx context.Context, actorUserID, firmID, targetID int64) error {
	extraOpen, err := db.Select[int64](ctx, `SELECT id FROM opportunities WHERE firm_id = ? AND contact_id = ? AND status = 'open'
		ORDER BY created_at, id OFFSET 1`, firmID, targetID)
	if err != nil {
		return err
	}
	for _, oppID := range extraOpen {
		if _, err := crmfollowups.CancelOpen(ctx, firmID, crmfollowups.Scope{OpportunityID: oppID}, crmfollowups.CancelMerged, &actorUserID); err != nil {
			return err
		}
	}

	return nil
}
