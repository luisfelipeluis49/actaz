package sitetheme

import (
	"context"
	"database/sql"
	"errors"
	"fmt"

	"github.com/google/uuid"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/storage"

	"github.com/luisfelipeluis49/actaz/models"
)

// MsgStale is the refusal for a form built on an older revision of the theme.
const MsgStale = "O tema do site foi alterado por outro usuário. Recarregue a página e tente novamente."

// LockOrCreate loads the firm's theme row with a row lock, creating the
// default row first when the firm has none. Every theme change starts here,
// so two administrators serialize and the revision check sees the latest row.
func LockOrCreate(ctx context.Context, firmID int64) (models.FirmSiteTheme, error) {
	row, err := model.Query[models.FirmSiteTheme]().WhereEq("firm_id", firmID).LockForUpdate().First(ctx)
	if !errors.Is(err, sql.ErrNoRows) {
		return row, err
	}

	// ON CONFLICT: a parallel first save inserted it between the read and here.
	if _, err := db.Exec(ctx, "INSERT INTO firm_site_themes (firm_id) VALUES (?) ON CONFLICT (firm_id) DO NOTHING", firmID); err != nil {
		return row, err
	}

	return model.Query[models.FirmSiteTheme]().WhereEq("firm_id", firmID).LockForUpdate().First(ctx)
}

// Today is the São Paulo calendar date, stored with each theme change.
func Today(ctx context.Context) string {
	zone, err := loadZone()
	if err != nil {
		return date.Now(ctx).UTC().Format("2006-01-02")
	}

	return date.Now(ctx).In(zone).Format("2006-01-02")
}

// StoreAsset writes a sanitized image under a random name: the visitor's
// file name never reaches the disk.
func StoreAsset(ctx context.Context, firmID int64, kind Kind, data []byte) (string, error) {
	path := fmt.Sprintf("firms/%d/%s-%s.png", firmID, kind.Field, uuid.NewString())

	return path, storage.Use(DiskName).Put(ctx, path, data)
}

// DeleteAsset removes a stored image; a failure leaves an orphan file, which
// is harmless, so it is not an error of the request.
func DeleteAsset(ctx context.Context, path *string) {
	if path != nil {
		_ = storage.Use(DiskName).Delete(ctx, *path)
	}
}
