package bootstrap

import (
	"log/slog"
	"sync"

	fw "go.laravel.com/config"

	"github.com/luisfelipeluis49/actaz/support/sitetheme"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

type durableDisk struct {
	name, driverVar, bucketVar, localRoot string
}

// durableDisks are the Vault (ADR 0047) and public site assets (ADR 0059)
// disks, in the order the Rust boot warning lists them.
var durableDisks = []durableDisk{
	{vault.DiskName, "VAULT_STORAGE_DRIVER", "VAULT_S3_BUCKET", "storage/app/private/vault"},
	{sitetheme.DiskName, "PUBLIC_SITE_ASSETS_STORAGE_DRIVER", "PUBLIC_SITE_ASSETS_S3_BUCKET", "storage/app/public/site-assets"},
}

// configureDisks adds the storage disks of the application. Durable disks are
// local by default and S3 when their driver var is s3; a Laravel Cloud bucket
// with the same name replaces them.
func configureDisks(cfg *fw.Config, env *fw.Env) {
	for _, disk := range durableDisks {
		addDurableDisk(cfg, env, disk)
	}
	if _, attached := cfg.Filesystems.Disks[vault.FilingProofsDisk]; !attached {
		cfg.Filesystems.Disks[vault.FilingProofsDisk] = fw.LocalDisk{Root: "storage/app/filing-proofs"}
	}
	warnEphemeralDisks(cfg)
}

func addDurableDisk(cfg *fw.Config, env *fw.Env, disk durableDisk) {
	if _, attached := cfg.Filesystems.Disks[disk.name]; attached {
		return
	}
	if env.String(disk.driverVar, "local") == "s3" {
		cfg.Filesystems.Disks[disk.name] = fw.S3Disk{Bucket: env.String(disk.bucketVar, "")}
		return
	}
	cfg.Filesystems.Disks[disk.name] = fw.LocalDisk{Root: disk.localRoot}
}

// EphemeralDurableDisks names the durable disks (Vault, public site assets)
// that resolve to a container-local disk. The caller decides whether that
// matters (it does only in production).
func EphemeralDurableDisks(disks map[string]fw.Disk) []string {
	names := []string{}

	for _, disk := range durableDisks {
		if _, local := disks[disk.name].(fw.LocalDisk); local {
			names = append(names, disk.name)
		}
	}

	return names
}

var warnOnce sync.Once

func warnEphemeralDisks(cfg *fw.Config) {
	if cfg.App.Env != fw.Production {
		return
	}
	local := EphemeralDurableDisks(cfg.Filesystems.Disks)
	if len(local) == 0 {
		return
	}
	warnOnce.Do(func() {
		slog.Warn("durable disks use container-local storage in production and are wiped on each deploy; "+
			"set VAULT_STORAGE_DRIVER=s3 or PUBLIC_SITE_ASSETS_STORAGE_DRIVER=s3 (or attach a Laravel Cloud bucket)",
			"disks", local)
	})
}
