package crypto

import (
	"context"
	"fmt"
	"slices"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
)

// Options tunes a rotation run.
type Options struct {
	DryRun    bool // count what would change, write nothing
	BatchSize int  // rows per query; 100 by default
	// Services rotate the ModeService columns, each in its own transaction. A service port adds its Rotator here.
	Services []ServiceRotator
}

// ServiceRotator rotates the columns the owning service knows how to handle (see Column.Note).
type ServiceRotator struct {
	Name string
	Run  func(ctx context.Context, dryRun bool) (int64, error)
}

// Result is the outcome for one column or service.
type Result struct {
	Name      string
	Rewritten int64
	Pending   bool // a ModeService column no Rotator handled
}

// Rotate re-encrypts, with the current APP_KEY, every registered value that only a previous key opens. It rewrites
// ciphertext and recomputed blind indexes, never plaintext. Each column runs in its own transaction, so a failure
// leaves the earlier columns rotated and the command can simply be run again. Remove the old key from
// APP_PREVIOUS_KEYS only when no Result is Pending and a second run rewrites nothing.
func Rotate(ctx context.Context, opts Options) ([]Result, error) {
	if opts.BatchSize <= 0 {
		opts.BatchSize = 100
	}
	var results []Result
	for _, col := range Columns {
		if col.Mode == ModeService {
			continue
		}
		n, err := db.TransactionValue(ctx, func(ctx context.Context) (int64, error) { return rotateColumn(ctx, col, opts) })
		if err != nil {
			return results, err
		}
		results = append(results, Result{Name: col.Key(), Rewritten: n})
	}

	services, err := rotateServices(ctx, opts)

	return append(results, services...), err
}

func rotateServices(ctx context.Context, opts Options) ([]Result, error) {
	var results []Result
	for _, s := range opts.Services {
		n, err := db.TransactionValue(ctx, func(ctx context.Context) (int64, error) { return s.Run(ctx, opts.DryRun) })
		if err != nil {
			return results, fmt.Errorf("crypto: service rotator %s failed", s.Name)
		}
		results = append(results, Result{Name: s.Name, Rewritten: n})
	}

	return append(results, pendingColumnResults(opts)...), nil
}

// pendingColumnResults lists the ModeService columns, so a run never looks complete while a service port is missing.
func pendingColumnResults(opts Options) []Result {
	var results []Result
	for _, col := range Columns {
		if col.Mode == ModeService && !slices.ContainsFunc(opts.Services, func(s ServiceRotator) bool { return s.Name == col.Table }) {
			results = append(results, Result{Name: col.Key(), Pending: true})
		}
	}

	return results
}

func rotateColumn(ctx context.Context, col Column, opts Options) (int64, error) {
	restore, err := lift(ctx, col)
	if err != nil {
		return 0, err
	}
	n, err := scan(ctx, col, opts)
	if err != nil {
		return n, err
	}

	return n, restore(ctx)
}

type scanRow struct {
	ID     string `db:"id"` // text, so uuid keys scan too; written back with a cast
	FirmID int64  `db:"firm_id"`
	AADID  int64  `db:"aad_id"`
	Value  string `db:"value"`
}

func scan(ctx context.Context, col Column, opts Options) (int64, error) {
	k, err := loadKeys(ctx)
	if err != nil {
		return 0, err
	}
	total, after := int64(0), col.firstID()
	for {
		rows, err := db.Select[scanRow](ctx, selectSQL(col), after, opts.BatchSize)
		if err != nil || len(rows) == 0 {
			return total, err
		}
		n, err := rotateBatch(ctx, col, rows, k, opts.DryRun)
		total += n
		if err != nil {
			return total, err
		}
		after = rows[len(rows)-1].ID
	}
}

func loadKeys(ctx context.Context) (rowKeys, error) {
	keys, err := AppKeys(ctx)
	if err != nil {
		return rowKeys{}, err
	}
	encrypter, err := crypt.From(ctx)
	if err != nil {
		return rowKeys{}, ErrKey
	}

	return rowKeys{encrypter, keys}, nil
}

func rotateBatch(ctx context.Context, col Column, rows []scanRow, k rowKeys, dryRun bool) (int64, error) {
	var n int64
	for _, row := range rows {
		changed, err := rotateRow(ctx, col, row, k, dryRun)
		if err != nil {
			return n, fmt.Errorf("crypto: %s row %s: %w", col.Key(), row.ID, err)
		}
		if changed {
			n++
		}
	}

	return n, nil
}

type rowKeys struct {
	encrypter *crypt.Encrypter
	app       [][]byte
}

// selectSQL names only registry identifiers, never input; registry_test.go checks they are plain snake_case.
func selectSQL(col Column) string {
	firm, aad := "0", "id"
	if col.Index != nil || col.Mode == ModeWrappedKey {
		firm = "firm_id"
	}
	if col.AADIDColumn != "" {
		aad = col.AADIDColumn
	}
	filter := ""
	if col.Filter != "" {
		filter = " and " + col.Filter
	}

	return fmt.Sprintf("select id::text as id, %s as firm_id, %s as aad_id, %s as value from %s where id > ?::%s and %s is not null%s order by id limit ? for update",
		firm, aad, col.Column, col.Table, col.idType(), col.Column, filter)
}

func rotateRow(ctx context.Context, col Column, row scanRow, k rowKeys, dryRun bool) (bool, error) {
	if col.Mode == ModeWrappedKey {
		return rotateWrapped(ctx, col, row, k.app, dryRun)
	}
	var value crypt.Encrypted[string]
	if err := value.Decrypt(k.encrypter, row.Value); err != nil {
		return false, ErrDecrypt
	}
	if !value.UsesPreviousKey() || dryRun {
		return value.UsesPreviousKey(), nil
	}
	payload, err := value.Encrypt(k.encrypter)
	if err != nil {
		return false, err
	}

	return true, write(ctx, col, row, payload, k.app[0], value.Value)
}

func write(ctx context.Context, col Column, row scanRow, payload string, current []byte, plain string) error {
	if col.Index == nil {
		_, err := db.Exec(ctx, fmt.Sprintf("update %s set %s = ? where id = ?::%s", col.Table, col.Column, col.idType()), payload, row.ID)

		return err
	}
	index := Index(current, col.Index.Label, row.FirmID, plain)
	_, err := db.Exec(ctx, fmt.Sprintf("update %s set %s = ?, %s = ? where id = ?::%s", col.Table, col.Column, col.Index.Column, col.idType()), payload, index, row.ID)

	return err
}

func rotateWrapped(ctx context.Context, col Column, row scanRow, keys [][]byte, dryRun bool) (bool, error) {
	key, usedPrevious, err := UnwrapDataKey(keys, row.FirmID, row.AADID, row.Value)
	if err != nil || !usedPrevious {
		return false, err
	}
	if dryRun {
		return true, nil
	}
	wrapped, err := WrapDataKey(keys, row.FirmID, row.AADID, &key)
	if err != nil {
		return false, err
	}
	_, err = db.Exec(ctx, fmt.Sprintf("update %s set %s = ? where id = ?::%s", col.Table, col.Column, col.idType()), wrapped, row.ID)

	return true, err
}
