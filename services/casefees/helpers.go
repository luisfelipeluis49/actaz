package casefees

import (
	"context"
	"strings"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

func lockFirm(ctx context.Context, firmID int64) error {
	return finance.LockFirm(ctx, firmID)
}

func requireMember(ctx context.Context, firmID, membershipID int64) error {
	if !hasRow(ctx, "SELECT id FROM firm_user WHERE firm_id = ? AND id = ? AND active", firmID, membershipID) {
		return httperr.NotFound()
	}

	return nil
}

func requireContact(ctx context.Context, firmID, contactID int64, kind string) error {
	type cRow struct {
		Type string `db:"contact_type"`
	}
	rows, err := db.Select[cRow](ctx, "SELECT contact_type FROM contacts WHERE firm_id = ? AND id = ?", firmID, contactID)
	if err != nil || len(rows) == 0 {
		return notFoundOrErr(err)
	}
	if kind == "client" && rows[0].Type != "client" {
		return httperr.NotFound()
	}

	return nil
}

func auditTx(ctx context.Context, firmID, userID int64, action, subjectType string, subjectID int64, meta any) error {
	return finance.AuditTx(ctx, firmID, userID, action, subjectType, &subjectID, meta)
}

func recordTransition(ctx context.Context, firmID, eventID int64, from *string, to, dt string, evidence *string, membershipID int64) error {
	enc, err := encryptOptional(ctx, evidence)
	if err != nil {
		return err
	}
	_, err = db.Exec(ctx, `INSERT INTO case_fee_event_transitions (firm_id, event_id, from_stage, to_stage, transitioned_on, evidence_reference_encrypted, actor_membership_id)
		VALUES (?, ?, ?, ?, ?::date, ?, ?)`, firmID, eventID, from, to, dt, enc, membershipID)

	return err
}

func validDate(v string) bool {
	_, err := date.Parse(v)

	return err == nil
}

func encryptStr(ctx context.Context, s string) (string, error) {
	enc, err := crypt.From(ctx)
	if err != nil {
		return "", err
	}

	return crypt.NewEncrypted(s).Encrypt(enc)
}

func encryptOptional(ctx context.Context, s *string) (*string, error) {
	if s == nil {
		return nil, nil
	}
	trimmed := strings.TrimSpace(*s)
	if trimmed == "" {
		return nil, nil
	}
	cipher, err := encryptStr(ctx, trimmed)
	if err != nil {
		return nil, err
	}

	return &cipher, nil
}

func decryptStr(ctx context.Context, payload string) (string, error) {
	enc, err := crypt.From(ctx)
	if err != nil {
		return "", err
	}
	var dec crypt.Encrypted[string]
	if err := dec.Decrypt(enc, payload); err != nil {
		return "", err
	}

	return dec.Value, nil
}

func decryptOptional(ctx context.Context, payload *string) (*string, error) {
	if payload == nil {
		return nil, nil
	}
	val, err := decryptStr(ctx, *payload)
	if err != nil {
		return nil, err
	}

	return &val, nil
}

func hasRow(ctx context.Context, sql string, args ...any) bool {
	type one struct {
		ID int64 `db:"id"`
	}
	rows, err := db.Select[one](ctx, sql, args...)

	return err == nil && len(rows) > 0
}

func boolQuery(ctx context.Context, sql string, args ...any) (bool, error) {
	type bRow struct {
		Yes bool `db:"yes"`
	}
	rows, err := db.Select[bRow](ctx, sql, args...)
	if err != nil || len(rows) == 0 {
		return false, err
	}

	return rows[0].Yes, nil
}

func notFoundOrErr(err error) error {
	if err != nil {
		return err
	}

	return httperr.NotFound()
}
