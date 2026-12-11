package feature_test

import (
	"testing"
	"time"

	"go.laravel.com/laraveltest"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/tests"
)

func TestTheHomePageRendersTheSiteHomeComponent(t *testing.T) {
	client := tests.New(t)

	client.Get("/").
		AssertOK().
		AssertInertia("Site/Home").
		AssertProp("seo.firmName", "Gammaro & Gonçalves Advogados").
		AssertProp("publicIdentity", nil).
		AssertProp("siteTheme.palette_key", "default").
		AssertTitle("Home | Gammaro & Gonçalves")
}

func TestTheRootViewCarriesThePageObjectAndTheBuiltAssets(t *testing.T) {
	client := tests.New(t)

	client.Get("/").
		AssertOK().
		AssertSee(`<html lang="pt-BR">`).
		AssertSee(`data-page`).
		AssertSee(`"component":"Site/Home"`)
}

func TestEveryPageReceivesTheSharedPropsOfAGuest(t *testing.T) {
	client := tests.New(t, laraveltest.Env(map[string]string{"APP_NAME": "ActaZ"})).Freeze()
	year := client.Now().In(location(t)).Year()

	client.Get("/").AssertOK().AssertInertiaMatches(func(props *webtest.JSON) {
		props.Equals("errors", map[string]any{}).
			Equals("name", "ActaZ").
			Equals("copyrightYear", year).
			Equals("status", nil).
			Equals("siteIdentity", nil).
			Equals("supervisor_name", nil).
			Count("notifications", 0).
			Scope("auth", func(auth *webtest.JSON) {
				auth.Equals("user", nil).
					Count("permissions", 0).
					Equals("can_receive_follow_ups", false).
					Equals("is_administrator", false)
			})
	})
}

func TestTheSharedPropsKeepTheRustKeys(t *testing.T) {
	client := tests.New(t)

	client.Get("/").AssertOK().AssertInertiaMatches(func(props *webtest.JSON) {
		props.Has("errors").Has("siteIdentity").Has("supervisor_name").Has("notifications").
			Has("copyrightYear").Has("name").Has("auth").Has("seo").Has("publicIdentity").Has("siteTheme")
	})
}

func location(t *testing.T) *time.Location {
	t.Helper()

	zone, err := time.LoadLocation("America/Sao_Paulo")
	if err != nil {
		t.Fatal(err)
	}

	return zone
}
