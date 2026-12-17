package bootstrap

import (
	"slices"
	"testing"

	fw "go.laravel.com/config"
)

func disksFor(vars map[string]string, preset map[string]fw.Disk) map[string]fw.Disk {
	cfg := fw.Default()
	cfg.Filesystems.Disks = preset
	if preset == nil {
		cfg.Filesystems.Disks = map[string]fw.Disk{}
	}
	configureDisks(cfg, fw.NewEnv(vars))

	return cfg.Filesystems.Disks
}

func isLocal(d fw.Disk) bool { _, ok := d.(fw.LocalDisk); return ok }
func isS3(d fw.Disk) bool    { _, ok := d.(fw.S3Disk); return ok }

func assetsS3Env() map[string]string {
	return map[string]string{
		"PUBLIC_SITE_ASSETS_STORAGE_DRIVER": "s3", "PUBLIC_SITE_ASSETS_S3_BUCKET": "assets-bucket",
		"AWS_DEFAULT_REGION": "sa-east-1",
	}
}

func TestSiteAssetsDefaultToLocalDisk(t *testing.T) {
	t.Parallel()

	if !isLocal(disksFor(nil, nil)["public_site_assets"]) {
		t.Fatal("default must be local")
	}

	other := disksFor(map[string]string{"PUBLIC_SITE_ASSETS_STORAGE_DRIVER": "local"}, nil)
	if !isLocal(other["public_site_assets"]) {
		t.Fatal("another driver must stay local")
	}
}

func TestSiteAssetsUseS3WhenDriverIsS3(t *testing.T) {
	t.Parallel()

	disks := disksFor(assetsS3Env(), nil)
	if !isS3(disks["public_site_assets"]) || !isLocal(disks["vault"]) {
		t.Fatalf("disks = %+v", disks)
	}
}

func TestVaultUsesS3WhenDriverIsS3(t *testing.T) {
	t.Parallel()

	disks := disksFor(map[string]string{"VAULT_STORAGE_DRIVER": "s3", "VAULT_S3_BUCKET": "vault-bucket"}, nil)
	if !isS3(disks["vault"]) || !isLocal(disks["public_site_assets"]) {
		t.Fatalf("disks = %+v", disks)
	}
}

func TestLaravelCloudBucketWinsOverVariables(t *testing.T) {
	t.Parallel()

	preset := map[string]fw.Disk{"public_site_assets": fw.S3Disk{Bucket: "cloud-bucket"}}
	disk, ok := disksFor(assetsS3Env(), preset)["public_site_assets"].(fw.S3Disk)
	if !ok || disk.Bucket != "cloud-bucket" {
		t.Fatalf("the pre-existing S3 disk must stay: %+v", disk)
	}
}

func TestWarningListsLocalDurableDisks(t *testing.T) {
	t.Parallel()

	got := EphemeralDurableDisks(disksFor(nil, nil))
	if !slices.Equal(got, []string{"vault", "public_site_assets"}) {
		t.Fatalf("got %v", got)
	}
}

func TestWarningIsEmptyForS3Disks(t *testing.T) {
	t.Parallel()

	disks := disksFor(map[string]string{
		"VAULT_STORAGE_DRIVER": "s3", "VAULT_S3_BUCKET": "v",
		"PUBLIC_SITE_ASSETS_STORAGE_DRIVER": "s3", "PUBLIC_SITE_ASSETS_S3_BUCKET": "a",
	}, nil)
	if got := EphemeralDurableDisks(disks); len(got) != 0 {
		t.Fatalf("got %v", got)
	}
}

func TestWarningReportsOnlyTheLocalDiskWhenVaultIsACloudBucket(t *testing.T) {
	t.Parallel()

	disks := disksFor(nil, map[string]fw.Disk{"vault": fw.S3Disk{Bucket: "cloud-vault"}})
	if got := EphemeralDurableDisks(disks); !slices.Equal(got, []string{"public_site_assets"}) {
		t.Fatalf("got %v", got)
	}
}
