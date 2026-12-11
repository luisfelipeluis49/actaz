package feature_test

import (
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestEveryPublicPageRenders(t *testing.T) {
	t.Parallel()

	client := tests.New(t)
	pages := [][2]string{
		{"/", "Site/Home"},
		{"/escritorio", "Site/Office"},
		{"/atuacao", "Site/PracticeAreas"},
		{"/atuacao/direito-tributario", "Site/PracticeArea"},
		{"/agendamento", "Site/Booking"},
		{"/clientes", "Site/Clients"},
		{"/contato", "Site/Contact"},
		{"/privacidade", "Site/Privacy"},
	}

	for _, page := range pages {
		client.Get(page[0]).AssertOK().AssertInertia(page[1])
	}
}

func TestUnknownPracticeAreaIsNotFound(t *testing.T) {
	t.Parallel()

	tests.New(t).Get("/atuacao/direito-espacial").AssertStatus(http.StatusNotFound)
}

func TestPrivacyPageUsesTheResolvedFirmsRevocationChannel(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t).WithDomain("outro-" + tests.Unique("d") + ".example.test")
	firm.Model.Phone = tests.Text("+55 11 98989-8989")
	identity := models.PublicSiteIdentity{RevocationPhone: tests.Text("+55 11 99987-6543")}
	firm.SetIdentity(identity)

	response := firm.Client.Do(httptest.NewRequest(http.MethodGet, "http://"+*firm.Model.Domain+"/privacidade", nil))

	response.AssertOK().
		AssertInertia("Site/Privacy").
		AssertProp("controller.name", firm.Model.Name).
		AssertProp("controller.email", nil).
		AssertProp("controller.phone", "+5511999876543")
}
