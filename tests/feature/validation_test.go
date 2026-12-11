package feature_test

import (
	"net/url"
	"testing"

	fw "go.laravel.com/config"
	"go.laravel.com/inertia"
	"go.laravel.com/routing"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/tests"
)

type enabledForm struct {
	Enabled *bool  `json:"enabled"`
	Name    string `json:"name"`
}

func (enabledForm) Authorize(*web.Request) error { return nil }

func (f *enabledForm) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.Enabled, rule.Required), rule.Field(&f.Name, rule.Required))
}

func formRoutes(route *routing.Router, _ *fw.Config) {
	route.Get("/form", func(*web.Request) *web.Response { return inertia.Render("Auth/Login") })
	route.Post("/toast", func(r *web.Request) *web.Response {
		inertia.Flash(r, "toast", "Salvo.")

		return web.Redirect("/form")
	})
	route.Post("/form", func(r *web.Request) *web.Response {
		if _, err := r.Validate[enabledForm](); err != nil {
			return web.Fail(err)
		}

		if r.URL.Query().Get("taken") != "" {
			return web.Invalid("email", "Este e-mail já está em uso.")
		}

		return web.Redirect("/form").With("status", "Distribuição automática atualizada.")
	})
}

func TestAnInertiaFormGetsOneStringPerField(t *testing.T) {
	client := tests.Visit(tests.NewWithRoutes(t, formRoutes))

	res := client.From("/form").Post("/form", url.Values{}).
		AssertInertia("Auth/Login").
		AssertProp("errors.enabled", "The enabled field is required.").
		AssertProp("errors.name", "The name field is required.")

	tests.AssertValidation422(t, res, "enabled")
}

func TestAJSONRequestGetsA422WithArrays(t *testing.T) {
	client := tests.NewWithRoutes(t, formRoutes).WithHeader("Accept", "application/json")

	res := client.PostJSON("/form", map[string]any{"name": "x"})
	tests.AssertValidation422(t, res, "enabled")
	res.AssertUnprocessable().
		AssertExactJSON(map[string]any{
			"message": "The enabled field is required.",
			"errors":  map[string][]string{"enabled": {"The enabled field is required."}},
		})
}

func TestTheStatusFlashReachesTheNextPage(t *testing.T) {
	client := tests.Visit(tests.NewWithRoutes(t, formRoutes))

	client.From("/form").Post("/form", url.Values{"enabled": {"true"}, "name": {"x"}}).
		AssertInertia("Auth/Login").
		AssertProp("status", "Distribuição automática atualizada.")
}

func TestAHandlerFieldErrorKeepsItsPortugueseMessageInBothShapes(t *testing.T) {
	client := tests.NewWithRoutes(t, formRoutes)
	form := url.Values{"enabled": {"true"}, "name": {"x"}}

	tests.Visit(client).From("/form").Post("/form?taken=1", form).
		AssertInertia("Auth/Login").
		AssertProp("errors.email", "Este e-mail já está em uso.")

	client.WithHeader("Accept", "application/json").PostJSON("/form?taken=1", map[string]any{"enabled": true, "name": "x"}).
		AssertUnprocessable().
		AssertExactJSON(map[string]any{
			"message": "Este e-mail já está em uso.",
			"errors":  map[string][]string{"email": {"Este e-mail já está em uso."}},
		})
}

func TestAnInertiaFlashArrivesInTheFlashFieldNotInProps(t *testing.T) {
	client := tests.Visit(tests.NewWithRoutes(t, formRoutes))

	client.From("/form").Post("/toast", url.Values{}).
		AssertInertia("Auth/Login").
		AssertFlash("toast", "Salvo.").
		AssertPropMissing("toast")
}
