package docvalidation

import (
	"context"
	"encoding/json"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
)

// ScrubForCaseOnSeal registers with legalcase.OnSealChange to scrub requirement labels and findings when sealed.
func ScrubForCaseOnSeal(ctx context.Context, firmID, caseID int64, sealed bool) error {
	if !sealed {
		return nil
	}

	return ScrubForCase(ctx, firmID, caseID, "[sigiloso]")
}

// ScrubForCase scrubs encrypted labels, review notes, findings, and detected dates for a legal case.
func ScrubForCase(ctx context.Context, firmID, caseID int64, placeholder string) error {
	textEnc, issuesEnc, err := encryptPlaceholder(ctx, placeholder)
	if err != nil {
		return err
	}
	prev, err := enableScrubGUC(ctx, "actaz.erasure")
	if err != nil {
		return err
	}
	err = execScrubCaseSQL(ctx, firmID, caseID, textEnc, issuesEnc)
	_ = restoreScrubGUC(ctx, "actaz.erasure", prev)

	return err
}

func enableScrubGUC(ctx context.Context, key string) (string, error) {
	prev, err := db.SelectOne[*string](ctx, "SELECT current_setting(?, true)", key)
	if err != nil {
		return "", err
	}
	if _, err := db.Exec(ctx, "SELECT set_config(?, 'on', true)", key); err != nil {
		return "", err
	}
	if prev == nil {
		return "", nil
	}

	return *prev, nil
}

func restoreScrubGUC(ctx context.Context, key, prev string) error {
	val := "off"
	if prev != "" {
		val = prev
	}
	_, err := db.Exec(ctx, "SELECT set_config(?, ?, true)", key, val)

	return err
}

func execScrubCaseSQL(ctx context.Context, firmID, caseID int64, textEnc, issuesEnc string) error {
	if _, err := db.Exec(ctx, `UPDATE document_requirements SET label_encrypted = ?,
		review_notes_encrypted = CASE WHEN review_notes_encrypted IS NOT NULL THEN ? ELSE NULL END, updated_at = ?
		WHERE firm_id = ? AND legal_case_id = ?`, textEnc, textEnc, date.Now(ctx).UTC(), firmID, caseID); err != nil {
		return err
	}
	_, err := db.Exec(ctx, `UPDATE document_validation_results r SET issues_json_encrypted = ?,
		summary_encrypted = CASE WHEN r.summary_encrypted IS NOT NULL THEN ? ELSE NULL END,
		detected_issue_date = NULL, detected_expiry_date = NULL
		FROM document_requirements req WHERE r.firm_id = req.firm_id AND r.requirement_id = req.id
		AND req.firm_id = ? AND req.legal_case_id = ?`, issuesEnc, textEnc, firmID, caseID)

	return err
}

// ScrubForContact deletes (lead erasure) or scrubs (client anonymization) document validation rows for contactID.
func ScrubForContact(ctx context.Context, firmID, contactID int64, deleteRows bool, placeholder string) error {
	prev, err := enableScrubGUC(ctx, "actaz.crm_erasure")
	if err != nil {
		return err
	}
	if deleteRows {
		err = deleteContactRequirements(ctx, firmID, contactID)
	} else {
		err = scrubContactRequirements(ctx, firmID, contactID, placeholder)
	}
	_ = restoreScrubGUC(ctx, "actaz.crm_erasure", prev)

	return err
}

func deleteContactRequirements(ctx context.Context, firmID, contactID int64) error {
	if _, err := db.Exec(ctx, `DELETE FROM document_validation_results r USING document_requirements req
		WHERE r.firm_id = req.firm_id AND r.requirement_id = req.id AND req.firm_id = ? AND req.contact_id = ?`,
		firmID, contactID); err != nil {
		return err
	}
	_, err := db.Exec(ctx, "DELETE FROM document_requirements WHERE firm_id = ? AND contact_id = ?", firmID, contactID)

	return err
}

func scrubContactRequirements(ctx context.Context, firmID, contactID int64, placeholder string) error {
	textEnc, issuesEnc, err := encryptPlaceholder(ctx, placeholder)
	if err != nil {
		return err
	}
	if _, err := db.Exec(ctx, `UPDATE document_requirements SET label_encrypted = ?,
		review_notes_encrypted = CASE WHEN review_notes_encrypted IS NOT NULL THEN ? ELSE NULL END, updated_at = ?
		WHERE firm_id = ? AND contact_id = ?`, textEnc, textEnc, date.Now(ctx).UTC(), firmID, contactID); err != nil {
		return err
	}
	_, err = db.Exec(ctx, `UPDATE document_validation_results r SET issues_json_encrypted = ?,
		summary_encrypted = CASE WHEN r.summary_encrypted IS NOT NULL THEN ? ELSE NULL END,
		detected_issue_date = NULL, detected_expiry_date = NULL
		FROM document_requirements req WHERE r.firm_id = req.firm_id AND r.requirement_id = req.id
		AND req.firm_id = ? AND req.contact_id = ?`, issuesEnc, textEnc, firmID, contactID)

	return err
}

// ScrubForMember scrubs review notes authored by a removed member while preserving case validation findings.
func ScrubForMember(ctx context.Context, firmID, userID int64, placeholder string) error {
	textEnc, err := crypt.EncryptString(ctx, placeholder)
	if err != nil {
		return err
	}
	_, err = db.Exec(ctx, `UPDATE document_requirements SET review_notes_encrypted = ?, updated_at = ?
		WHERE firm_id = ? AND reviewed_by_id = ? AND review_notes_encrypted IS NOT NULL`,
		textEnc, date.Now(ctx).UTC(), firmID, userID)

	return err
}

func encryptPlaceholder(ctx context.Context, placeholder string) (string, string, error) {
	textEnc, err := crypt.EncryptString(ctx, placeholder)
	if err != nil {
		return "", "", err
	}
	raw, err := json.Marshal([]string{placeholder})
	if err != nil {
		return "", "", err
	}
	issuesEnc, err := crypt.EncryptString(ctx, string(raw))

	return textEnc, issuesEnc, err
}
