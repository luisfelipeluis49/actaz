package commands

import (
	"context"
	"errors"
	"flag"
	"fmt"

	"go.laravel.com/console"

	"github.com/luisfelipeluis49/actaz/support/sealed"
)

// ErrPendingColumns is returned by a real run that left a column to its owning service, so a script cannot take the
// old key out of APP_PREVIOUS_KEYS while ciphertext still needs it.
var ErrPendingColumns = errors.New("sealed:rotate-keys: columns still depend on their owning service; keep the old key in APP_PREVIOUS_KEYS (--allow-pending acknowledges this)")

// SealedRotateKeys is `sealed:rotate-keys` (ADR 0014): after an APP_KEY rotation it re-encrypts every registered value
// that only a previous key opens, and recomputes blind indexes with the new key.
type SealedRotateKeys struct {
	services     []sealed.ServiceRotator
	dryRun       bool
	batch        int
	allowPending bool
}

// NewSealedRotateKeys builds the command. services are the per-service rotations that need more than a column rewrite:
// a service port passes its sealed.ServiceRotator here, named after the table it covers, which clears that table's
// "pending" line.
func NewSealedRotateKeys(services []sealed.ServiceRotator) *SealedRotateKeys {
	return &SealedRotateKeys{services: services}
}

func (*SealedRotateKeys) Name() string { return "sealed:rotate-keys" }

func (*SealedRotateKeys) Description() string {
	return "Re-encrypt values still under a key in APP_PREVIOUS_KEYS and recompute blind indexes"
}

func (c *SealedRotateKeys) Flags(flags *flag.FlagSet) {
	flags.BoolVar(&c.dryRun, "dry-run", false, "Count what would be rewritten and write nothing")
	flags.IntVar(&c.batch, "batch", sealed.DefaultBatchSize, "Rows read per query")
	flags.BoolVar(&c.allowPending, "allow-pending", false, "Exit 0 even when columns remain for their owning service")
}

func (c *SealedRotateKeys) Run(ctx context.Context, out *console.Console) error {
	if c.batch <= 0 {
		c.batch = sealed.DefaultBatchSize
	}
	out.Linef("batch size: %d", c.batch)
	results, err := sealed.Rotate(ctx, sealed.Options{DryRun: c.dryRun, BatchSize: c.batch, Services: c.services})
	if err != nil {
		// The error names a table, column and row id, never a value or a key.
		return fmt.Errorf("sealed:rotate-keys stopped (earlier columns are rotated, run it again): %w", err)
	}
	if pending := report(out, results, c.dryRun); pending > 0 && !c.dryRun && !c.allowPending {
		return ErrPendingColumns
	}

	return nil
}

func verbFor(dryRun bool) string {
	if dryRun {
		return "would be re-encrypted (dry run)"
	}

	return "re-encrypted"
}

// report prints the outcome and returns how many columns are still pending.
func report(out *console.Console, results []sealed.Result, dryRun bool) (pending int) {
	var rewritten int64
	for _, r := range results {
		rewritten += r.Rewritten
		if r.Pending {
			pending++
		}
		if r.Rewritten > 0 {
			out.Linef("%s\t%d", r.Name, r.Rewritten)
		}
	}
	out.Successf("%d values %s.", rewritten, verbFor(dryRun))
	if pending > 0 {
		out.Warnf("%d columns still depend on the service that owns them and were not rotated: keep the old key in APP_PREVIOUS_KEYS.", pending)
	}

	return pending
}
