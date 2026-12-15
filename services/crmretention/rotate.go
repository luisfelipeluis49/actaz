package crmretention

import (
	"context"
	"encoding/json"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/crmconflicts"
	"github.com/luisfelipeluis49/actaz/support/sealed"
)

type conflictPartyRow struct {
	ID              int64  `db:"id"`
	FirmID          int64  `db:"firm_id"`
	OpposingParties string `db:"opposing_parties"`
}

type encodedParty struct {
	NameKey       string  `json:"name_key"`
	Document      *string `json:"document"`
	DocumentIndex *string `json:"document_index"`
}

// KeyRotators returns the sealed.ServiceRotator for crm_conflict_records.opposing_parties.
func KeyRotators() []sealed.ServiceRotator {
	return []sealed.ServiceRotator{
		{Name: "crm_conflict_records", Run: rotateConflictParties},
	}
}

func rotateConflictParties(ctx context.Context, dryRun bool) (int64, error) {
	rows, err := db.Select[conflictPartyRow](ctx,
		"SELECT id, firm_id, opposing_parties::text AS opposing_parties FROM crm_conflict_records WHERE jsonb_array_length(opposing_parties) > 0 ORDER BY id")
	if err != nil {
		return 0, err
	}
	var count int64
	for _, row := range rows {
		changed, err := rotateOneConflictRecord(ctx, row, dryRun)
		if err != nil {
			return count, err
		}
		if changed {
			count++
		}
	}

	return count, nil
}

func rotateOneConflictRecord(ctx context.Context, row conflictPartyRow, dryRun bool) (bool, error) {
	var parties []encodedParty
	if err := json.Unmarshal([]byte(row.OpposingParties), &parties); err != nil {
		return false, err
	}
	changed, err := rewrapParties(ctx, row.FirmID, parties)
	if err != nil || !changed || dryRun {
		return changed, err
	}

	return true, saveRotatedParties(ctx, row.ID, parties)
}

func rewrapParties(ctx context.Context, firmID int64, parties []encodedParty) (bool, error) {
	var changed bool
	for i := range parties {
		if parties[i].Document == nil {
			continue
		}
		doc, idx, err := protectRotatedDoc(ctx, firmID, *parties[i].Document)
		if err != nil {
			return false, err
		}
		parties[i].Document = &doc
		parties[i].DocumentIndex = &idx
		changed = true
	}

	return changed, nil
}

func protectRotatedDoc(ctx context.Context, firmID int64, ciphertext string) (string, string, error) {
	plain, err := crypt.DecryptString(ctx, ciphertext)
	if err != nil {
		return "", "", err
	}
	doc, err := crypt.EncryptString(ctx, plain)
	if err != nil {
		return "", "", err
	}
	idx, err := crmconflicts.DocumentIndex(ctx, firmID, plain)

	return doc, idx, err
}

func saveRotatedParties(ctx context.Context, id int64, parties []encodedParty) error {
	raw, err := json.Marshal(parties)
	if err != nil {
		return err
	}

	return db.Transaction(ctx, func(txCtx context.Context) error {
		prev, err := setSetting(txCtx, "actaz.crm_conflict_rotation", "on")
		if err != nil {
			return err
		}
		defer func() { _, _ = setSetting(txCtx, "actaz.crm_conflict_rotation", prev) }()
		_, err = db.Exec(txCtx, "UPDATE crm_conflict_records SET opposing_parties = ?::jsonb WHERE id = ?", string(raw), id)

		return err
	})
}
