package routes

import (
	"go.laravel.com/routing"

	"github.com/luisfelipeluis49/actaz/handlers/calculators"
)

// registerLawRoutes registers the law vertical's routes. It runs inside the
// authenticated group.
func registerLawRoutes(route *routing.Router) {
	route.Get("/erp/juridico/calculadoras", calculators.Index)
	route.Post("/erp/juridico/calculadoras/correcao", calculators.Correction)
	route.Post("/erp/juridico/calculadoras/verbas-rescisorias", calculators.Severance)
	route.Post("/erp/juridico/calculadoras/honorarios", calculators.Fee)
	route.Post("/erp/juridico/calculadoras/parcelas", calculators.Installments)
}
