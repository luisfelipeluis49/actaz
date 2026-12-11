package tenancy

import (
	"database/sql"
	"errors"
	"net/http"
	"strings"

	fw "go.laravel.com/config"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
)

// PublicFirm resolves the firm of a public website request by the request's
// host. Only in the local and testing environments does an unknown host fall
// back to the firm named by ACTAZ_DEFAULT_FIRM_SLUG; everywhere else it is a
// 404. It returns a nil firm and no error when the fallback names no firm.
func PublicFirm(r *web.Request) (*models.Firm, error) {
	host := strings.ToLower(strings.TrimSuffix(r.Hostname(), "."))

	firm, err := firmBy(r, "domain", host)
	if err != nil || firm != nil {
		return firm, err
	}

	env := fw.From(r).App.Env
	if env != fw.Local && env != fw.Testing {
		return nil, &web.Error{Status: http.StatusNotFound}
	}

	return firmBy(r, "slug", services.From(r).Settings.DefaultFirmSlug)
}

func firmBy(r *web.Request, column, value string) (*models.Firm, error) {
	firm, err := model.Query[models.Firm]().WhereEq(column, value).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	if err != nil {
		return nil, err
	}

	return &firm, nil
}
