package commands

import (
	"context"
	"flag"
	"fmt"

	"go.laravel.com/console"

	"github.com/luisfelipeluis49/actaz/support/sealed"
)

// serviceRotators are the per-service rotations that need more than a column rewrite. A service port adds its
// sealed.ServiceRotator here, named after the table it covers, which clears that table's "pending" line.
var serviceRotators []sealed.ServiceRotator

// SealedRotateKeys is `sealed:rotate-keys` (ADR 0014): after an APP_KEY rotation it re-encrypts every registered value
// that only a previous key opens, and recomputes blind indexes with the new key.
type SealedRotateKeys struct {
	dryRun bool
	batch  int
}

func (*SealedRotateKeys) Name() string { return "sealed:rotate-keys" }

func (*SealedRotateKeys) Description() string {
	return "Re-encrypt values still under a key in APP_PREVIOUS_KEYS and recompute blind indexes"
}

func (c *SealedRotateKeys) Flags(flags *flag.FlagSet) {
	flags.BoolVar(&c.dryRun, "dry-run", false, "Count what would be rewritten and write nothing")
	flags.IntVar(&c.batch, "batch", 100, "Rows read per query")
}

func (c *SealedRotateKeys) Run(ctx context.Context, out *console.Console) error {
	results, err := sealed.Rotate(ctx, sealed.Options{DryRun: c.dryRun, BatchSize: c.batch, Services: serviceRotators})
	if err != nil {
		// The error names a table, column and row id, never a value or a key.
		return fmt.Errorf("sealed:rotate-keys stopped (earlier columns are rotated, run it again): %w", err)
	}
	report(out, results, c.dryRun)

	return nil
}

func verbFor(dryRun bool) string {
	if dryRun {
		return "a recriptografar (simulação)"
	}

	return "recriptografados"
}

func report(out *console.Console, results []sealed.Result, dryRun bool) {
	var rewritten int64
	pending := 0
	for _, r := range results {
		rewritten += r.Rewritten
		if r.Pending {
			pending++
		}
		if r.Rewritten > 0 {
			out.Linef("%s\t%d", r.Name, r.Rewritten)
		}
	}
	out.Successf("%d valores %s.", rewritten, verbFor(dryRun))
	if pending > 0 {
		out.Warnf("%d colunas ainda dependem do serviço que as possui e não foram rotacionadas: mantenha a chave antiga em APP_PREVIOUS_KEYS.", pending)
	}
}
