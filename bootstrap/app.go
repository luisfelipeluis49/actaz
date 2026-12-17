// Package bootstrap configures the ActaZ application.
package bootstrap

import (
	"sync"

	laravel "go.laravel.com"
	"go.laravel.com/db"
	"go.laravel.com/db/postgres"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/commands"
	"github.com/luisfelipeluis49/actaz/database/migrations"
	"github.com/luisfelipeluis49/actaz/database/seeders"
	"github.com/luisfelipeluis49/actaz/jobs"
	"github.com/luisfelipeluis49/actaz/listeners/activitylog"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/resources"
	"github.com/luisfelipeluis49/actaz/routes"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/portal"
	"github.com/luisfelipeluis49/actaz/support/docvalidation"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

var registerHooksOnce sync.Once

// Options returns the application's configuration. Production and tests both
// start from it, so tests run the application that ships.
func Options() laravel.Options {
	registerHooks()
	return laravel.Options{
		Routes:     laravel.Routes{Web: routes.Web, API: routes.API, Health: "/up"},
		Views:      resources.Views,
		Middleware: middleware,
		Configure:  configureDisks,
		Drivers:    []db.Driver{postgres.Driver},
		Migrations: migrations.All,
		Seeders:    seeders.All,
		Commands:   commands.All,
		Jobs:       registeredJobs(),
		Listeners:  activitylog.All,
		Services:   laravel.BuildServices(services.New),
		Users:      []laravel.UserProvider{laravel.Users[models.User](models.Users{})},
		Errors:     web.Errors{DontFlash: sealedTextFields},
	}
}

func registeredJobs() []any {
	return []any{
		jobs.CheckTribunalFreshness{},
		jobs.ImportTJSPCalendar{},
		jobs.ReconcileCadernos{},
		jobs.SweepDocumentObligations{},
		jobs.SweepFollowUps{},
		jobs.SyncDomicilio{},
		jobs.ValidateDocumentRequirement{},
		jobs.ApplyCrmRetention{},
		jobs.SweepPortal{},
	}
}

func registerHooks() {
	registerHooksOnce.Do(func() {
		legalcase.OnSealChange(vault.ResealForCase)
		legalcase.OnSealChange(portal.OnCaseSealChange)
		legalcase.OnPortalReset(portal.DisableForCase)
		legalcase.OnSealChange(docvalidation.ScrubForCaseOnSeal)
		docvalidation.RegisterDispatcher(jobs.DispatchValidateDocument)
	})
}

// sealedTextFields is the free text of a case, which is encrypted at rest when
// the case is sealed (ADR 0014): a rejected form must not copy it into the
// session as old input. The pages keep their own form state, so no page needs
// the flash.
var sealedTextFields = []string{"title", "case_number", "subject", "opposing_party", "description", "terms", "pricing", "party_name", "document", "justification", "minimum_cents"}
