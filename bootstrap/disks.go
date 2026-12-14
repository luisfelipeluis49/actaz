package bootstrap

import (
	fw "go.laravel.com/config"

	"github.com/luisfelipeluis49/actaz/support/sitetheme"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// configureDisks adds the storage disks of the application. Durable disks are
// local by default and S3 when their driver var is s3; a Laravel Cloud bucket
// with the same name replaces them.
func configureDisks(cfg *fw.Config, env *fw.Env) {
	addDurableDisk(cfg, env, sitetheme.DiskName, "PUBLIC_SITE_ASSETS_STORAGE_DRIVER", "PUBLIC_SITE_ASSETS_S3_BUCKET", "storage/app/public/site-assets")
	addDurableDisk(cfg, env, vault.DiskName, "VAULT_STORAGE_DRIVER", "VAULT_S3_BUCKET", "storage/app/private/vault")
	if _, attached := cfg.Filesystems.Disks[vault.FilingProofsDisk]; !attached {
		cfg.Filesystems.Disks[vault.FilingProofsDisk] = fw.LocalDisk{Root: "storage/app/filing-proofs"}
	}
}

func addDurableDisk(cfg *fw.Config, env *fw.Env, name, driverVar, bucketVar, localRoot string) {
	if _, attached := cfg.Filesystems.Disks[name]; attached {
		return
	}
	if env.String(driverVar, "local") == "s3" {
		cfg.Filesystems.Disks[name] = fw.S3Disk{Bucket: env.String(bucketVar, "")}
		return
	}
	cfg.Filesystems.Disks[name] = fw.LocalDisk{Root: localRoot}
}
