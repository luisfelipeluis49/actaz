package routes

import (
	"go.laravel.com/routing"

	"github.com/luisfelipeluis49/actaz/handlers/crmcontacts"
)

// registerCrmRoutes holds the CRM routes behind the login. It is the only CRM
// entry point in this package, so parallel module ports do not collide.
func registerCrmRoutes(route *routing.Router) {
	route.Get("/erp/crm/contacts", crmcontacts.Index)
	route.Get("/erp/crm/clientes", crmcontacts.Index)
	route.Get("/erp/crm/contacts.csv", crmcontacts.Export)
	route.Get("/erp/crm/triagem", crmcontacts.Create)
	route.Post("/erp/crm/contacts", crmcontacts.Store)
}
