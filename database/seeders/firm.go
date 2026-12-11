package seeders

import (
	"context"

	fw "go.laravel.com/config"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// demoFirmSlug is the natural key of the demo firm.
const demoFirmSlug = "gammaro-goncalves"

// demoEnvironment reports whether demo identities and demo users may be seeded:
// only the local and testing environments, never staging or production.
func demoEnvironment(ctx context.Context) bool {
	env := fw.From(ctx).App.Env

	return env == fw.Local || env == fw.Testing
}

func ptr[T any](v T) *T { return &v }

// demoFaq is the two-question FAQ of the demo firm, as in the Rust seeder.
func demoFaq() []models.FaqItem {
	return []models.FaqItem{
		{
			Question: "Como acompanhar meu processo?",
			Answer:   "Clientes cadastrados podem acompanhar andamentos e prazos pelo Portal do Cliente ou pelo WhatsApp oficial do escritório.",
		},
		{
			Question: "Quais áreas o escritório atende?",
			Answer:   "Atuamos em Direito Empresarial, do Trabalho, Tributário, Societário, Recuperação Judicial e Falência, do Consumidor, Imobiliário e Administrativo.",
		},
	}
}

// The OAB registration and address below are placeholders on purpose: the
// Rust seeder ships them (seeds.md, "firms") until the partners and the Figma
// supply the real values, and the parity check compares them as they are.
//
// firm creates the demo firm unless its slug exists. An existing firm is left
// untouched: its name, identity and FAQ are never refreshed. The database
// triggers seed its funnel stages, rate bands, tax profile and categories.
func firm(ctx context.Context) error {
	exists, err := model.Query[models.Firm]().WhereEq("slug", demoFirmSlug).Exists(ctx)
	if err != nil || exists {
		return err
	}

	demo := models.Firm{
		Name:            "Gammaro & Gonçalves Advogados",
		Slug:            demoFirmSlug,
		OabRegistration: ptr("OAB/SP (placeholder — confirmar com sócios)"),
		Address:         ptr("São Paulo, SP (placeholder — confirmar com Figma)"),
		Phone:           ptr("+55 11 0000-0000"),
		WhatsappNumber:  ptr("5511900000000"),
		FaqItems:        db.NewJSON(demoFaq()),
	}
	if demoEnvironment(ctx) {
		demo.PublicSiteIdentity = demoIdentity()
	}

	return model.Create(ctx, &demo)
}

func demoIdentity() *db.JSON[models.PublicSiteIdentity] {
	identity := db.NewJSON(models.PublicSiteIdentity{
		ResponsibleName: ptr("Escritório de Demonstração"),
		Registrations:   []models.OabRegistration{{Number: "9999999", State: "SP"}},
		RevocationEmail: ptr("privacidade@example.test"),
	})

	return &identity
}

// financeCategories adds the finance categories every firm needs. The firm
// trigger seeds most of them; seed_finance_categories completes the set and
// tarifas_bancarias is the one the Rust seeder adds on top.
func financeCategories(ctx context.Context) error {
	if _, err := db.Exec(ctx, "SELECT seed_finance_categories(id) FROM firms"); err != nil {
		return err
	}

	_, err := db.Exec(ctx, `INSERT INTO finance_categories (firm_id, code, name, nature)
		SELECT id, 'tarifas_bancarias', 'Tarifas bancárias', 'despesa' FROM firms
		ON CONFLICT (firm_id, code) DO NOTHING`)

	return err
}
