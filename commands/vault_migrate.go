package commands

import (
	"context"
	"strings"
	"time"

	"go.laravel.com/console"
	"go.laravel.com/db"
	"go.laravel.com/storage"

	"github.com/luisfelipeluis49/actaz/support/vault"
)

// VaultMigrateFilingProofs idempotently moves legacy filing proofs into encrypted Vault storage.
type VaultMigrateFilingProofs struct{}

func (VaultMigrateFilingProofs) Name() string { return "vault:migrate-filing-proofs" }

func (VaultMigrateFilingProofs) Description() string {
	return "Idempotently move existing filing-proof objects into encrypted Vault storage"
}

type proofTarget struct {
	FirmID int64 `db:"firm_id"`
	ID     int64 `db:"id"`
}

func (VaultMigrateFilingProofs) Run(ctx context.Context, out *console.Console) error {
	proofs, err := db.Select[proofTarget](ctx, "SELECT firm_id, id FROM filing_proofs WHERE erased_at IS NULL ORDER BY firm_id, id")
	if err != nil {
		return err
	}
	moved, already, err := migrateProofTargets(ctx, proofs)
	if err != nil {
		return err
	}
	out.Successf("%d comprovantes movidos; %d já estavam no Cofre.", moved, already)

	return nil
}

func migrateProofTargets(ctx context.Context, proofs []proofTarget) (int, int, error) {
	var moved, already int
	for _, p := range proofs {
		didMove, err := vault.MigrateOneProof(ctx, p.FirmID, p.ID)
		if err != nil {
			return moved, already, err
		}
		if didMove {
			moved++
		} else {
			already++
		}
	}

	return moved, already, nil
}

// VaultSweepOrphans removes unreferenced encrypted Vault objects older than 24 hours.
type VaultSweepOrphans struct{}

func (VaultSweepOrphans) Name() string { return "vault:sweep-orphans" }

func (VaultSweepOrphans) Description() string {
	return "Remove unreferenced encrypted objects left in the Vault disk"
}

func (VaultSweepOrphans) Run(ctx context.Context, out *console.Console) error {
	referenced, err := referencedVaultPaths(ctx)
	if err != nil {
		return err
	}
	removed, err := sweepVaultDisk(ctx, referenced, time.Now().Add(-24*time.Hour))
	if err != nil {
		return err
	}
	out.Successf("%d arquivos órfãos do Cofre removidos.", removed)

	return nil
}

func referencedVaultPaths(ctx context.Context) (map[string]bool, error) {
	paths, err := db.Select[string](ctx, `SELECT storage_path FROM vault_documents WHERE disk = ?
		UNION SELECT storage_path FROM vault_document_versions WHERE disk = ?`, vault.DiskName, vault.DiskName)
	if err != nil {
		return nil, err
	}
	set := make(map[string]bool, len(paths))
	for _, p := range paths {
		set[p] = true
	}

	return set, nil
}

func sweepVaultDisk(ctx context.Context, referenced map[string]bool, cutoff time.Time) (int, error) {
	disk := storage.Use(vault.DiskName)
	removed := 0
	for path, err := range disk.AllFiles(ctx, "firms") {
		if err != nil {
			return removed, err
		}
		del, err := sweepOneOrphan(ctx, disk, referenced, cutoff, path)
		if err != nil {
			return removed, err
		}
		if del {
			removed++
		}
	}

	return removed, nil
}

func sweepOneOrphan(ctx context.Context, disk *storage.Disk, referenced map[string]bool, cutoff time.Time, path string) (bool, error) {
	if !strings.HasSuffix(path, ".v1.enc") || referenced[path] {
		return false, nil
	}
	meta, err := disk.Stat(ctx, path)
	if err != nil || meta.LastModified.IsZero() || !meta.LastModified.Before(cutoff) {
		return false, err
	}
	if err := disk.Delete(ctx, path); err != nil {
		return false, err
	}

	return true, nil
}
