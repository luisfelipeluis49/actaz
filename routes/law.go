package routes

import (
	"go.laravel.com/routing"

	"github.com/luisfelipeluis49/actaz/handlers/calculators"
	"github.com/luisfelipeluis49/actaz/handlers/credentials"
)

// registerLawRoutes registers the law vertical's routes. It runs inside the
// authenticated group.
func registerLawRoutes(route *routing.Router) {
	route.Get("/erp/juridico/calculadoras", calculators.Index)
	route.Post("/erp/juridico/calculadoras/correcao", calculators.Correction)
	route.Post("/erp/juridico/calculadoras/verbas-rescisorias", calculators.Severance)
	route.Post("/erp/juridico/calculadoras/honorarios", calculators.Fee)
	route.Post("/erp/juridico/calculadoras/parcelas", calculators.Installments)

	route.Get("/erp/juridico/cofre", credentials.Index)
	route.Post("/erp/juridico/cofre", credentials.Store)
	route.Put("/erp/juridico/cofre/{id}", credentials.Update)
	route.Delete("/erp/juridico/cofre/{id}", credentials.Destroy)
	route.Post("/erp/juridico/cofre/{id}/revelacao", credentials.Reveal)
}
