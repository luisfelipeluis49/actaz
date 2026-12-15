package crmdedupe

import (
	"context"

	"go.laravel.com/db"
)

func relocateAll(ctx context.Context, firmID, sourceID, targetID int64) (map[string]int64, error) {
	if err := setMergeGuards(ctx, true); err != nil {
		return nil, err
	}
	moved := map[string]int64{}
	if err := countOppChildren(ctx, firmID, sourceID, moved); err != nil {
		return nil, err
	}
	if err := moveDirectTables(ctx, firmID, sourceID, targetID, moved); err != nil {
		return nil, err
	}
	if err := moveSpecialTables(ctx, firmID, sourceID, targetID, moved); err != nil {
		return nil, err
	}

	return moved, setMergeGuards(ctx, false)
}

func setMergeGuards(ctx context.Context, on bool) error {
	if on {
		if _, err := db.Exec(ctx, "SET CONSTRAINTS ALL DEFERRED"); err != nil {
			return err
		}
		_, err := db.Exec(ctx, "SET LOCAL actaz.crm_merge = 'on'")

		return err
	}
	if _, err := db.Exec(ctx, "SET LOCAL actaz.crm_merge = 'off'"); err != nil {
		return err
	}
	_, err := db.Exec(ctx, "SET CONSTRAINTS ALL IMMEDIATE")

	return err
}

func countOppChildren(ctx context.Context, firmID, sourceID int64, moved map[string]int64) error {
	for key, table := range map[string]string{
		"proposals":           "proposals",
		"opposing_parties":    "opportunity_opposing_parties",
		"conflict_clearances": "conflict_clearances",
	} {
		n, err := db.SelectOne[int64](ctx, `SELECT count(*) FROM `+table+` child
			JOIN opportunities o ON o.firm_id = child.firm_id AND o.id = child.opportunity_id
			WHERE o.firm_id = ? AND o.contact_id = ?`, firmID, sourceID)
		if err != nil {
			return err
		}
		moved[key] = n
	}

	return nil
}

var directContactTables = map[string]string{
	"opportunities": "opportunities", "consents": "contact_consents", "interactions": "contact_interactions",
	"follow_ups": "follow_ups", "checklists": "intake_checklists", "legal_cases": "legal_cases",
	"domicilio_clients": "domicilio_clients", "whatsapp_threads": "whatsapp_threads",
	"whatsapp_messages": "whatsapp_messages", "data_subject_requests": "data_subject_requests",
	"finance_charges": "finance_charges", "finance_entry_links": "finance_entry_links",
	"client_fund_receipts": "client_fund_receipts", "fee_retention_authorizations": "fee_retention_authorizations",
	"client_fund_statements": "client_fund_statements", "finance_title_links": "finance_title_links",
	"collection_outbox": "collection_outbox",
}

func moveDirectTables(ctx context.Context, firmID, sourceID, targetID int64, moved map[string]int64) error {
	for key, table := range directContactTables {
		n, err := updateContactID(ctx, table, firmID, sourceID, targetID)
		if err != nil {
			return err
		}
		moved[key] = n
	}

	return moveUntrackedTables(ctx, firmID, sourceID, targetID)
}

func moveUntrackedTables(ctx context.Context, firmID, sourceID, targetID int64) error {
	for _, table := range []string{"vault_documents", "signature_signers", "document_obligations", "document_generations"} {
		if _, err := updateContactID(ctx, table, firmID, sourceID, targetID); err != nil {
			return err
		}
	}

	return nil
}

func updateContactID(ctx context.Context, table string, firmID, sourceID, targetID int64) (int64, error) {
	res, err := db.Exec(ctx, "UPDATE "+table+" SET contact_id = ? WHERE firm_id = ? AND contact_id = ?", targetID, firmID, sourceID)
	if err != nil {
		return 0, err
	}

	return res.RowsAffected()
}

func moveSpecialTables(ctx context.Context, firmID, sourceID, targetID int64, moved map[string]int64) error {
	if err := movePortalAccess(ctx, firmID, sourceID, targetID, moved); err != nil {
		return err
	}
	if err := moveCaptureEntries(ctx, firmID, sourceID, targetID, moved); err != nil {
		return err
	}
	if err := moveFinanceContactDocs(ctx, firmID, sourceID, targetID, moved); err != nil {
		return err
	}

	return moveClientFundBankDetails(ctx, firmID, sourceID, targetID, moved)
}

func movePortalAccess(ctx context.Context, firmID, sourceID, targetID int64, moved map[string]int64) error {
	res, err := db.Exec(ctx, `UPDATE portal_accesses SET contact_id = ? WHERE firm_id = ? AND contact_id = ?
		AND NOT EXISTS (SELECT 1 FROM portal_accesses t WHERE t.firm_id = ? AND t.contact_id = ?)`,
		targetID, firmID, sourceID, firmID, targetID)
	if err != nil {
		return err
	}
	n, _ := res.RowsAffected()
	moved["portal_accesses"] = n
	_, err = db.Exec(ctx, "DELETE FROM portal_accesses WHERE firm_id = ? AND contact_id = ?", firmID, sourceID)

	return err
}

func moveCaptureEntries(ctx context.Context, firmID, sourceID, targetID int64, moved map[string]int64) error {
	res, err := db.Exec(ctx, `UPDATE channel_capture_entries
		SET contact_id = ?, potential_duplicate = FALSE, duplicate_candidate_ids = '[]'::jsonb, updated_at = now()
		WHERE firm_id = ? AND contact_id = ?`, targetID, firmID, sourceID)
	if err != nil {
		return err
	}
	n, _ := res.RowsAffected()
	moved["channel_capture_entries"] = n
	_, err = db.Exec(ctx, `UPDATE channel_capture_entries
		SET potential_duplicate = FALSE, duplicate_candidate_ids = '[]'::jsonb, updated_at = now()
		WHERE firm_id = ? AND contact_id = ? AND potential_duplicate = TRUE
		  AND duplicate_candidate_ids @> to_jsonb(?::bigint)`, firmID, targetID, sourceID)

	return err
}

func moveFinanceContactDocs(ctx context.Context, firmID, sourceID, targetID int64, moved map[string]int64) error {
	n, err := db.SelectOne[int64](ctx, "SELECT count(*) FROM finance_contact_documents WHERE firm_id = ? AND contact_id = ?", firmID, sourceID)
	if err != nil {
		return err
	}
	moved["finance_contact_documents"] = n
	if _, err := db.Exec(ctx, `INSERT INTO finance_contact_documents (firm_id, contact_id, document_kind, document_encrypted, updated_by, updated_at)
		SELECT firm_id, ?, document_kind, document_encrypted, updated_by, now() FROM finance_contact_documents
		WHERE firm_id = ? AND contact_id = ? ON CONFLICT (firm_id, contact_id) DO NOTHING`, targetID, firmID, sourceID); err != nil {
		return err
	}
	_, err = db.Exec(ctx, "DELETE FROM finance_contact_documents WHERE firm_id = ? AND contact_id = ?", firmID, sourceID)

	return err
}

func moveClientFundBankDetails(ctx context.Context, firmID, sourceID, targetID int64, moved map[string]int64) error {
	exists, err := db.SelectOne[bool](ctx, "SELECT EXISTS(SELECT 1 FROM client_fund_bank_details WHERE firm_id = ? AND contact_id = ?)", firmID, sourceID)
	if err != nil {
		return err
	}
	if exists {
		moved["client_fund_bank_details"] = 1
	} else {
		moved["client_fund_bank_details"] = 0
	}
	if _, err := db.Exec(ctx, `INSERT INTO client_fund_bank_details (firm_id, contact_id, details_encrypted, updated_at)
		SELECT firm_id, ?, details_encrypted, now() FROM client_fund_bank_details
		WHERE firm_id = ? AND contact_id = ? ON CONFLICT (firm_id, contact_id) DO NOTHING`, targetID, firmID, sourceID); err != nil {
		return err
	}
	_, err = db.Exec(ctx, "DELETE FROM client_fund_bank_details WHERE firm_id = ? AND contact_id = ?", firmID, sourceID)

	return err
}
