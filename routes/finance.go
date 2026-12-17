package routes

import (
	"go.laravel.com/routing"

	"github.com/luisfelipeluis49/actaz/handlers/finance"
)

// registerFinanceRoutes registers the Financeiro pages and actions. It runs
// inside the authenticated group.
func registerFinanceRoutes(route *routing.Router) {
	route.Get("/erp/financeiro", finance.Index)
	route.Post("/erp/financeiro/contas", finance.CreateAccount)
	route.Patch("/erp/financeiro/contas/{id}", finance.DeactivateAccount)
	route.Post("/erp/financeiro/contas/{id}/reativar", finance.ReactivateAccount)
	route.Post("/erp/financeiro/categorias", finance.CreateCategory)
	route.Patch("/erp/financeiro/categorias/{id}", finance.UpdateCategory)
	route.Post("/erp/financeiro/lancamentos", finance.CreateEntry)
	route.Post("/erp/financeiro/lancamentos/{id}/estornos", finance.ReverseEntry)
	route.Post("/erp/financeiro/transferencias", finance.Transfer)
	route.Patch("/erp/financeiro/configuracoes", finance.UpdateFiscalProfile)
	route.Get("/erp/financeiro/livro-caixa", finance.ShowBook)
	route.Get("/erp/financeiro/livro-caixa.csv", finance.ExportBook)
}
