package portal

import (
	"context"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
)

type portalEncPairRow struct {
	ID     int64   `db:"id"`
	FirmID int64   `db:"firm_id"`
	A      *string `db:"a"`
	B      *string `db:"b"`
}

type portalEncRow struct {
	ID     int64  `db:"id"`
	FirmID int64  `db:"firm_id"`
	Val    string `db:"val"`
}

// RotateEncryptedFields re-encrypts stale portal ciphertext using the active app key.
func RotateEncryptedFields(ctx context.Context) (int64, error) {
	var rotated int64
	for _, fn := range []func(context.Context) (int64, error){
		func(c context.Context) (int64, error) {
			return rotatePairTable(c, "portal_sessions", "ip_address_encrypted", "user_agent_encrypted")
		},
		rotateAuditLogs,
		rotateSingleCols,
	} {
		n, err := fn(ctx)
		if err != nil {
			return 0, err
		}
		rotated += n
	}
	return rotated, nil
}

func rotateSingleCols(ctx context.Context) (int64, error) {
	var rotated int64
	for _, spec := range singleColSpecs {
		m, err := rotateSingleCol(ctx, spec[0], spec[1])
		if err != nil {
			return 0, err
		}
		rotated += m
	}
	return rotated, nil
}

var singleColSpecs = [][2]string{
	{"legal_cases", "portal_status_summary_encrypted"},
	{"publications", "portal_summary_encrypted"},
	{"publications", "portal_summary_draft_encrypted"},
	{"document_requirements", "portal_instruction_encrypted"},
	{"document_requirements", "portal_client_message_encrypted"},
}

func rotateAuditLogs(ctx context.Context) (int64, error) {
	var count int64
	err := db.Transaction(ctx, func(ctx context.Context) error {
		prev, err := db.SelectOne[string](ctx, "SELECT COALESCE(current_setting('actaz.portal_key_rotation', true), '')")
		if err != nil {
			return err
		}
		if _, err := db.Exec(ctx, "SELECT set_config('actaz.portal_key_rotation', 'on', true)"); err != nil {
			return err
		}
		count, err = rotatePairTable(ctx, "portal_audit_logs", "ip_address_encrypted", "user_agent_encrypted")
		if err != nil {
			return err
		}
		_, err = db.Exec(ctx, "SELECT set_config('actaz.portal_key_rotation', ?, true)", prev)
		return err
	})
	return count, err
}

func rotatePairTable(ctx context.Context, table, colA, colB string) (int64, error) {
	rows, err := db.Select[portalEncPairRow](ctx, "SELECT id, firm_id, "+colA+" AS a, "+colB+" AS b FROM "+table+
		" WHERE "+colA+" IS NOT NULL OR "+colB+" IS NOT NULL")
	if err != nil {
		return 0, err
	}
	var count int64
	for _, r := range rows {
		ok, err := rotateOnePairRow(ctx, table, colA, colB, r)
		if err != nil {
			return 0, err
		}
		if ok {
			count++
		}
	}
	return count, nil
}

func rotateOnePairRow(ctx context.Context, table, colA, colB string, r portalEncPairRow) (bool, error) {
	changed, nextA, nextB, err := rotatePair(ctx, r.A, r.B)
	if err != nil || !changed {
		return false, err
	}
	_, err = db.Exec(ctx, "UPDATE "+table+" SET "+colA+" = ?, "+colB+" = ? WHERE firm_id = ? AND id = ?",
		nextA, nextB, r.FirmID, r.ID)
	return err == nil, err
}

func rotatePair(ctx context.Context, a, b *string) (bool, *string, *string, error) {
	ca, na, err := rotateOpt(ctx, a)
	if err != nil {
		return false, nil, nil, err
	}
	cb, nb, err := rotateOpt(ctx, b)
	return ca || cb, na, nb, err
}

func rotateOpt(ctx context.Context, val *string) (bool, *string, error) {
	if val == nil {
		return false, val, nil
	}
	encrypter, err := crypt.From(ctx)
	if err != nil {
		return false, nil, err
	}
	var v crypt.Encrypted[string]
	if err := v.Decrypt(encrypter, *val); err != nil || !v.UsesPreviousKey() {
		return false, val, err
	}
	next, err := crypt.EncryptString(ctx, v.Value)
	return true, &next, err
}

func rotateSingleCol(ctx context.Context, table, col string) (int64, error) {
	rows, err := db.Select[portalEncRow](ctx, "SELECT id, firm_id, "+col+" AS val FROM "+table+" WHERE "+col+" IS NOT NULL")
	if err != nil {
		return 0, err
	}
	var count int64
	for _, r := range rows {
		ok, err := rotateOneSingleRow(ctx, table, col, r)
		if err != nil {
			return 0, err
		}
		if ok {
			count++
		}
	}
	return count, nil
}

func rotateOneSingleRow(ctx context.Context, table, col string, r portalEncRow) (bool, error) {
	changed, next, err := rotateOpt(ctx, &r.Val)
	if err != nil || !changed {
		return false, err
	}
	_, err = db.Exec(ctx, "UPDATE "+table+" SET "+col+" = ? WHERE firm_id = ? AND id = ?", *next, r.FirmID, r.ID)
	return err == nil, err
}
