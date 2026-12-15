package portal

import (
	"context"

	"go.laravel.com/crypt"
)

func decryptString(ctx context.Context, val string) (string, error) {
	return crypt.DecryptString(ctx, val)
}
