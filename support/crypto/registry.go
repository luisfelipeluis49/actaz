package crypto

import "slices"

// Mode says how a column is rotated after an APP_KEY change.
type Mode int

const (
	// ModeDirect re-encrypts with a plain UPDATE.
	ModeDirect Mode = iota
	// ModeSetting needs a transaction-local setting (Column.Guard) that an immutability trigger honours.
	ModeSetting
	// ModeTrigger needs the append-only trigger named in Column.Guard disabled and re-enabled in the same transaction.
	ModeTrigger
	// ModeWrappedKey holds a Vault data key wrapped under APP_KEY.
	ModeWrappedKey
	// ModeService is rotated by the owning service's Rotator; Column.Note says why.
	ModeService
)

// BlindIndex is an index column recomputed from the decrypted value when the row is rotated.
type BlindIndex struct {
	Column string
	Label  string
}

// Column is one encrypted column. Rows are found by primary key `id`; key maintenance scans every tenant.
type Column struct {
	Table, Column string
	Mode          Mode
	Guard         string      // setting name (ModeSetting, ModeWrappedKey) or trigger name (ModeTrigger)
	Index         *BlindIndex // recomputed with the column
	Filter        string      // extra SQL condition, for rows that are erased
	AADIDColumn   string      // ModeWrappedKey: the column that is the AAD id when it is not `id`
	IDType        string      // primary key type when it is not bigint
	Note          string
}

func (c Column) idType() string {
	if c.IDType != "" {
		return c.IDType
	}

	return "bigint"
}

// firstID is the keyset start: below every key of the type.
func (c Column) firstID() string {
	if c.IDType == "uuid" {
		return "00000000-0000-0000-0000-000000000000"
	}

	return "0"
}

// Excluded names columns that look encrypted but are not rotated, with the reason. The registry test requires every
// `*_encrypted` column of the schema to be in Columns or here.
var Excluded = map[string]string{
	"filing_proofs.is_encrypted":      "a boolean flag, not ciphertext",
	"vault_documents.title_encrypted": "a Vault envelope under the document's data key, which rotation does not change",
}

// Columns is every encrypted column. A new encrypted column MUST be added here: the registry test fails otherwise, and
// sealed:rotate-keys (AGENTS.md section 10) only rotates what is listed.
var Columns = slices.Concat(directColumns, guardedColumns, triggerColumns, derivedColumns, wrappedKeyColumns, pendingColumns)

// Key is "table.column", the form Excluded and error messages use.
func (c Column) Key() string { return c.Table + "." + c.Column }
