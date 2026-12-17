package crmretention

import (
	"context"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/storage"

	"github.com/luisfelipeluis49/actaz/services/signing"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

const scrubbedPlaceholder = "[eliminado]"

func scrubContactDependents(ctx context.Context, firmID, contactID int64, client bool) ([]string, error) {
	for _, fn := range []func(context.Context, int64, int64) error{
		scrubFinanceLinks,
		scrubCrmChildren,
		scrubChannelCaptureAndDsr,
	} {
		if err := fn(ctx, firmID, contactID); err != nil {
			return nil, err
		}
	}
	if err := scrubExternalModules(ctx, firmID, contactID, !client); err != nil {
		return nil, err
	}
	if client {
		return nil, nil
	}

	return purgeLeadVault(ctx, firmID, contactID)
}

func scrubFinanceLinks(ctx context.Context, firmID, contactID int64) error {
	stmts := []string{
		"DELETE FROM finance_entry_links WHERE firm_id = ? AND contact_id = ? AND legal_case_id IS NULL",
		"UPDATE finance_entry_links SET contact_id = NULL WHERE firm_id = ? AND contact_id = ?",
		"UPDATE collection_outbox SET status = 'cancelado' WHERE firm_id = ? AND contact_id = ? AND status = 'pendente'",
		`UPDATE collection_reminders r SET active = false FROM finance_title_links l
		 WHERE r.firm_id = l.firm_id AND r.title_id = l.title_id AND l.firm_id = ? AND l.contact_id = ? AND r.active = true`,
		"DELETE FROM finance_title_links WHERE firm_id = ? AND contact_id = ? AND legal_case_id IS NULL",
		"UPDATE finance_title_links SET contact_id = NULL WHERE firm_id = ? AND contact_id = ?",
		"UPDATE finance_charges SET contact_id = NULL, payer_name_encrypted = NULL, payer_document_encrypted = NULL, updated_at = now() WHERE firm_id = ? AND contact_id = ?",
		"DELETE FROM finance_contact_documents WHERE firm_id = ? AND contact_id = ?",
	}

	return execEach(ctx, stmts, firmID, contactID)
}

func scrubCrmChildren(ctx context.Context, firmID, contactID int64) error {
	stmts := []string{
		"DELETE FROM contact_interactions WHERE firm_id = ? AND contact_id = ?",
		"DELETE FROM contact_consents WHERE firm_id = ? AND contact_id = ?",
		"DELETE FROM follow_ups WHERE firm_id = ? AND contact_id = ?",
		`DELETE FROM conflict_clearances c USING opportunities o
		 WHERE c.firm_id = ? AND o.firm_id = c.firm_id AND c.opportunity_id = o.id AND o.contact_id = ?`,
		"DELETE FROM opportunities WHERE firm_id = ? AND contact_id = ?",
	}

	return execEach(ctx, stmts, firmID, contactID)
}

func scrubChannelCaptureAndDsr(ctx context.Context, firmID, contactID int64) error {
	stmts := []string{
		"DELETE FROM channel_capture_entries WHERE firm_id = ? AND contact_id = ?",
		`UPDATE data_subject_requests
		 SET export_status = CASE WHEN export_status IN ('pending', 'processing', 'ready') THEN 'expired' ELSE export_status END,
		     export_vault_document_id = NULL, updated_at = now()
		 WHERE firm_id = ? AND contact_id = ?`,
	}

	return execEach(ctx, stmts, firmID, contactID)
}

func scrubExternalModules(ctx context.Context, firmID, contactID int64, deleteRows bool) error {
	if err := scrubDocValidation(ctx, firmID, contactID, deleteRows); err != nil {
		return err
	}
	if err := scrubPortal(ctx, firmID, contactID, deleteRows); err != nil {
		return err
	}
	if err := signing.ScrubContactIn(ctx, firmID, contactID); err != nil {
		return err
	}

	return scrubWhatsapp(ctx, firmID, contactID, deleteRows)
}

func scrubDocValidation(ctx context.Context, firmID, contactID int64, deleteRows bool) error {
	if deleteRows {
		return execEach(ctx, []string{
			`DELETE FROM document_validation_results r USING document_requirements req
			 WHERE r.firm_id = req.firm_id AND r.requirement_id = req.id AND req.firm_id = ? AND req.contact_id = ?`,
			"DELETE FROM document_requirements WHERE firm_id = ? AND contact_id = ?",
		}, firmID, contactID)
	}

	return anonymizeDocValidation(ctx, firmID, contactID)
}

func anonymizeDocValidation(ctx context.Context, firmID, contactID int64) error {
	textEnc, err := crypt.EncryptString(ctx, scrubbedPlaceholder)
	if err != nil {
		return err
	}
	issuesEnc, err := crypt.EncryptString(ctx, `["`+scrubbedPlaceholder+`"]`)
	if err != nil {
		return err
	}
	if _, err := db.Exec(ctx, anonymizeReqSQL, textEnc, textEnc, firmID, contactID); err != nil {
		return err
	}
	_, err = db.Exec(ctx, anonymizeResultSQL, issuesEnc, textEnc, firmID, contactID)

	return err
}

const anonymizeReqSQL = `UPDATE document_requirements SET label_encrypted = ?,
	review_notes_encrypted = CASE WHEN review_notes_encrypted IS NOT NULL THEN ? ELSE NULL END, updated_at = now()
	WHERE firm_id = ? AND contact_id = ?`

const anonymizeResultSQL = `UPDATE document_validation_results r SET issues_json_encrypted = ?,
	summary_encrypted = CASE WHEN r.summary_encrypted IS NOT NULL THEN ? ELSE NULL END,
	detected_issue_date = NULL, detected_expiry_date = NULL
	FROM document_requirements req
	WHERE r.firm_id = req.firm_id AND r.requirement_id = req.id AND req.firm_id = ? AND req.contact_id = ?`

func scrubPortal(ctx context.Context, firmID, contactID int64, erase bool) error {
	if err := execEach(ctx, []string{
		`UPDATE portal_sessions SET revoked_at = COALESCE(revoked_at, now()),
		 ip_address_encrypted = NULL, user_agent_encrypted = NULL, updated_at = now()
		 WHERE firm_id = ? AND contact_id = ?`,
		"DELETE FROM portal_login_tokens WHERE firm_id = ? AND contact_id = ?",
		"DELETE FROM portal_accesses WHERE firm_id = ? AND contact_id = ?",
	}, firmID, contactID); err != nil {
		return err
	}

	return scrubPortalAuditAndReqs(ctx, firmID, contactID, erase)
}

func scrubPortalAuditAndReqs(ctx context.Context, firmID, contactID int64, erase bool) error {
	auditSQL := "UPDATE portal_audit_logs SET ip_address_encrypted = NULL, user_agent_encrypted = NULL WHERE firm_id = ? AND contact_id = ?"
	if erase {
		auditSQL = "DELETE FROM portal_audit_logs WHERE firm_id = ? AND contact_id = ?"
	}
	if _, err := db.Exec(ctx, auditSQL, firmID, contactID); err != nil {
		return err
	}
	enc, err := crypt.EncryptString(ctx, scrubbedPlaceholder)
	if err != nil {
		return err
	}
	_, err = db.Exec(ctx,
		`UPDATE document_requirements SET portal_requested = false,
		 portal_instruction_encrypted = CASE WHEN portal_instruction_encrypted IS NOT NULL THEN ? ELSE NULL END,
		 portal_client_message_encrypted = CASE WHEN portal_client_message_encrypted IS NOT NULL THEN ? ELSE NULL END
		 WHERE firm_id = ? AND contact_id = ?`, enc, enc, firmID, contactID)

	return err
}

func scrubWhatsapp(ctx context.Context, firmID, contactID int64, erase bool) error {
	if erase {
		return execEach(ctx, []string{
			`DELETE FROM whatsapp_messages WHERE firm_id = ? AND (contact_id = ?
			 OR thread_id IN (SELECT id FROM whatsapp_threads WHERE firm_id = ? AND contact_id = ?))`,
			"DELETE FROM whatsapp_threads WHERE firm_id = ? AND contact_id = ?",
		}, firmID, contactID)
	}
	enc, err := crypt.EncryptString(ctx, scrubbedPlaceholder)
	if err != nil {
		return err
	}
	_, err = db.Exec(ctx,
		`UPDATE whatsapp_messages SET body_encrypted = ? WHERE firm_id = ? AND (contact_id = ?
		 OR thread_id IN (SELECT id FROM whatsapp_threads WHERE firm_id = ? AND contact_id = ?))`,
		enc, firmID, contactID, firmID, contactID)

	return err
}

func purgeLeadVault(ctx context.Context, firmID, contactID int64) ([]string, error) {
	verPaths, err := db.Select[string](ctx,
		`SELECT v.storage_path FROM vault_document_versions v
		 JOIN vault_documents d ON d.firm_id = v.firm_id AND d.id = v.document_id
		 WHERE d.firm_id = ? AND d.contact_id = ? AND `+purgeableVaultCond+` AND v.erased_at IS NULL FOR UPDATE OF v`,
		firmID, contactID)
	if err != nil {
		return nil, err
	}
	if err := eraseLeadVaultVersions(ctx, firmID, contactID); err != nil {
		return nil, err
	}
	docPaths, err := db.Select[*string](ctx, eraseLeadVaultDocsSQL, firmID, contactID)
	if err != nil {
		return nil, err
	}

	return collectPaths(verPaths, docPaths), nil
}

const purgeableVaultCond = `NOT (d.retention_obligation OR d.legal_hold OR COALESCE(d.retention_ends_on >= (now() AT TIME ZONE 'America/Sao_Paulo')::date, FALSE))`

const eraseLeadVaultDocsSQL = `UPDATE vault_documents d
	SET contact_id = NULL,
	    title_encrypted = CASE WHEN ` + purgeableVaultCond + ` THEN '' ELSE title_encrypted END,
	    data_key_encrypted = CASE WHEN ` + purgeableVaultCond + ` THEN '' ELSE data_key_encrypted END,
	    digitized_by_name_encrypted = CASE WHEN ` + purgeableVaultCond + ` THEN NULL ELSE digitized_by_name_encrypted END,
	    digitization_process_encrypted = CASE WHEN ` + purgeableVaultCond + ` THEN NULL ELSE digitization_process_encrypted END,
	    legal_hold_reason_encrypted = CASE WHEN ` + purgeableVaultCond + ` THEN NULL ELSE legal_hold_reason_encrypted END,
	    lifecycle_state = CASE WHEN ` + purgeableVaultCond + ` THEN 'descartado' ELSE lifecycle_state END,
	    deleted_at = CASE WHEN ` + purgeableVaultCond + ` THEN COALESCE(deleted_at, now()) ELSE deleted_at END,
	    erased_at = CASE WHEN ` + purgeableVaultCond + ` THEN COALESCE(erased_at, now()) ELSE erased_at END,
	    updated_at = now()
	WHERE d.firm_id = ? AND d.contact_id = ?
	RETURNING CASE WHEN ` + purgeableVaultCond + ` THEN storage_path ELSE NULL END`

func eraseLeadVaultVersions(ctx context.Context, firmID, contactID int64) error {
	prev, err := setSetting(ctx, "actaz.erasure", "on")
	if err != nil {
		return err
	}
	defer func() { _, _ = setSetting(ctx, "actaz.erasure", prev) }()
	_, err = db.Exec(ctx,
		`UPDATE vault_document_versions v
		 SET data_key_encrypted = '', change_note_encrypted = NULL,
		     storage_path = 'erased/versions/' || v.firm_id::text || '/' || v.id::text, erased_at = now()
		 FROM vault_documents d
		 WHERE v.firm_id = d.firm_id AND v.document_id = d.id
		   AND d.firm_id = ? AND d.contact_id = ? AND `+purgeableVaultCond+` AND v.erased_at IS NULL`,
		firmID, contactID)

	return err
}

func collectPaths(verPaths []string, docPaths []*string) []string {
	out := make([]string, 0, len(verPaths)+len(docPaths))
	out = append(out, verPaths...)
	for _, p := range docPaths {
		if p != nil {
			out = append(out, *p)
		}
	}

	return out
}

func deleteVaultObjects(ctx context.Context, paths []string) {
	disk := storage.Use(vault.DiskName)
	for _, p := range paths {
		_ = disk.Delete(ctx, p)
	}
}

func execEach(ctx context.Context, stmts []string, firmID, contactID int64) error {
	for _, q := range stmts {
		var err error
		if stringsCount(q) == 4 {
			_, err = db.Exec(ctx, q, firmID, contactID, firmID, contactID)
		} else {
			_, err = db.Exec(ctx, q, firmID, contactID)
		}
		if err != nil {
			return err
		}
	}

	return nil
}

func stringsCount(q string) int {
	n := 0
	for i := 0; i < len(q); i++ {
		if q[i] == '?' {
			n++
		}
	}

	return n
}
