package sealed

import (
	"context"
	"fmt"
	"regexp"
	"slices"
	"strconv"
	"strings"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
)

// DefaultBatchSize is the rows-per-query used when Options.BatchSize is not positive.
const DefaultBatchSize = 100

// Options tunes a rotation run.
type Options struct {
	DryRun    bool // count what would change, write nothing
	BatchSize int  // rows per query; DefaultBatchSize when not positive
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

// run is what one Rotate call shares across every column: its options and the keys, loaded once.
type run struct {
	opts Options
	keys rowKeys
}

// Rotate re-encrypts, with the current APP_KEY, every registered value that only a previous key opens. It rewrites
// ciphertext and recomputed blind indexes, never plaintext. Each column runs in its own transaction, so a failure
// leaves the earlier columns rotated and the command can simply be run again. Remove the old key from
// APP_PREVIOUS_KEYS only when no Result is Pending and a second run rewrites nothing. A dry run only reads: it never
// lifts a guard, disables a trigger or writes a row.
func Rotate(ctx context.Context, opts Options) ([]Result, error) {
	if opts.BatchSize <= 0 {
		opts.BatchSize = DefaultBatchSize
	}
	keys, err := loadKeys(ctx)
	if err != nil {
		return nil, err
	}
	results, err := run{opts: opts, keys: keys}.rotateColumns(ctx)
	if err != nil {
		return results, err
	}
	services, err := rotateServices(ctx, opts)

	return append(results, services...), err
}

func (r run) rotateColumns(ctx context.Context) ([]Result, error) {
	var results []Result
	for _, col := range Columns {
		if col.Mode == ModeService {
			continue
		}
		n, err := db.TransactionValue(ctx, func(ctx context.Context) (int64, error) { return r.rotateColumn(ctx, col) })
		if err != nil {
			return results, err
		}
		results = append(results, Result{Name: col.Key(), Rewritten: n})
	}

	return results, nil
}

// rotateServices runs the service rotators. A service error is replaced by a message naming only the service: those
// errors come from code that handles plaintext (names, documents), and an error string can carry a row value into
// the console, a log or a CI transcript.
func rotateServices(ctx context.Context, opts Options) ([]Result, error) {
	var results []Result
	for _, s := range opts.Services {
		n, err := db.TransactionValue(ctx, func(ctx context.Context) (int64, error) { return s.Run(ctx, opts.DryRun) })
		if err != nil {
			return results, fmt.Errorf("sealed: service rotator %s failed", s.Name)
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

func (r run) rotateColumn(ctx context.Context, col Column) (int64, error) {
	if r.opts.DryRun {
		return r.scan(ctx, col)
	}
	restore, err := lift(ctx, col)
	if err != nil {
		return 0, err
	}
	n, err := r.scan(ctx, col)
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

func (r run) scan(ctx context.Context, col Column) (int64, error) {
	total, after := int64(0), col.firstID()
	for {
		rows, err := db.Select[scanRow](ctx, selectSQL(col), after, r.opts.BatchSize)
		if err != nil || len(rows) == 0 {
			return total, err
		}
		n, err := r.rotateBatch(ctx, col, rows)
		total += n
		if err != nil {
			return total, err
		}
		after = rows[len(rows)-1].ID
	}
}

// loadKeys reads the encrypter and the APP_KEY list once; an unusable key list is an ErrKey.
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

func (r run) rotateBatch(ctx context.Context, col Column, rows []scanRow) (int64, error) {
	var n int64
	for _, row := range rows {
		changed, err := r.rotateRow(ctx, col, row)
		if err != nil {
			return n, fmt.Errorf("sealed: %s row %s: %w", col.Key(), row.ID, err)
		}
		if changed {
			n++
		}
	}

	return n, nil
}

// rowKeys is what a row needs to be opened and rewritten: the framework encrypter, which decrypts with any configured
// key and encrypts with the current one, and the raw APP_KEY list (current first) for the Vault and blind-index
// derivations that do not go through the encrypter.
type rowKeys struct {
	encrypter *crypt.Encrypter
	app       [][]byte
}

// selectSQL interpolates only registry identifiers, each through quoteIdent, never input.
func selectSQL(col Column) string {
	firm, aad := "0", "id"
	if col.Index != nil || col.Mode == ModeWrappedKey {
		firm = "firm_id"
	}
	if col.AADIDColumn != "" {
		aad = quoteIdent(col.AADIDColumn)
	}
	filter := ""
	if col.Filter != "" {
		filter = " and " + col.Filter // a fixed predicate from registry_data.go
	}
	column := quoteIdent(col.Column)

	return fmt.Sprintf("select id::text as id, %s as firm_id, %s as aad_id, %s as value from %s where id > ?::%s and %s is not null%s order by id limit ? for update",
		firm, aad, column, quoteIdent(col.Table), col.idType(), column, filter)
}

var identPattern = regexp.MustCompile(`^[a-z][a-z0-9_]*$`)

// quoteIdent double-quotes a table, column or trigger name. Registry names are plain snake_case; anything else is a
// programming error, so it panics instead of reaching the database.
func quoteIdent(name string) string {
	if !identPattern.MatchString(name) {
		panic("sealed: unsafe SQL identifier " + strconv.Quote(name))
	}

	return `"` + name + `"`
}

func (r run) rotateRow(ctx context.Context, col Column, row scanRow) (bool, error) {
	if col.Mode == ModeWrappedKey {
		return r.rotateWrapped(ctx, col, row)
	}
	var value crypt.Encrypted[string]
	if err := value.Decrypt(r.keys.encrypter, row.Value); err != nil {
		return false, ErrDecrypt
	}
	if !value.UsesPreviousKey() || r.opts.DryRun {
		return value.UsesPreviousKey(), nil
	}

	return true, r.reencrypt(ctx, col, row, value)
}

// reencrypt writes the value under the current key, with its blind index recomputed when the column has one.
func (r run) reencrypt(ctx context.Context, col Column, row scanRow, value crypt.Encrypted[string]) error {
	payload, err := value.Encrypt(r.keys.encrypter)
	if err != nil {
		return err
	}
	set := []assignment{{col.Column, payload}}
	if col.Index != nil {
		set = append(set, assignment{col.Index.Column, Index(r.keys.app[0], col.Index.Label, row.FirmID, value.Value)})
	}

	return updateColumns(ctx, col, row.ID, set...)
}

type assignment struct {
	column string
	value  any
}

// updateColumns is the one UPDATE the rotation issues: set the given columns of one row, found by primary key.
func updateColumns(ctx context.Context, col Column, id string, set ...assignment) error {
	parts, args := make([]string, 0, len(set)), make([]any, 0, len(set)+1)
	for _, a := range set {
		parts = append(parts, quoteIdent(a.column)+" = ?")
		args = append(args, a.value)
	}
	query := fmt.Sprintf("update %s set %s where id = ?::%s", quoteIdent(col.Table), strings.Join(parts, ", "), col.idType())
	_, err := db.Exec(ctx, query, append(args, id)...)

	return err
}

func (r run) rotateWrapped(ctx context.Context, col Column, row scanRow) (bool, error) {
	key, usedPrevious, err := UnwrapDataKey(r.keys.app, row.FirmID, row.AADID, row.Value)
	if err != nil || !usedPrevious {
		return false, err
	}
	if r.opts.DryRun {
		return true, nil
	}
	wrapped, err := WrapDataKey(r.keys.app, row.FirmID, row.AADID, &key)
	if err != nil {
		return false, err
	}

	return true, updateColumns(ctx, col, row.ID, assignment{col.Column, wrapped})
}
