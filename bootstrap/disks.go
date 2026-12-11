package bootstrap

import (
	fw "go.laravel.com/config"

	"github.com/luisfelipeluis49/actaz/support/sitetheme"
)

// configureDisks adds the storage disks of the application. The public site
// assets disk is local by default and S3 when PUBLIC_SITE_ASSETS_STORAGE_DRIVER
// is s3 (ADR 0059); a Laravel Cloud bucket with the same name replaces it.
func configureDisks(cfg *fw.Config, env *fw.Env) {
	if _, attached := cfg.Filesystems.Disks[sitetheme.DiskName]; attached {
		return
	}

	if env.String("PUBLIC_SITE_ASSETS_STORAGE_DRIVER", "local") == "s3" {
		cfg.Filesystems.Disks[sitetheme.DiskName] = fw.S3Disk{Bucket: env.String("PUBLIC_SITE_ASSETS_S3_BUCKET", "")}

		return
	}

	cfg.Filesystems.Disks[sitetheme.DiskName] = fw.LocalDisk{Root: "storage/app/public/site-assets"}
}
