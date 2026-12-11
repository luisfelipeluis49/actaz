package routes

import (
	"go.laravel.com/routing"

	"github.com/luisfelipeluis49/actaz/handlers/agenda"
)

// registerAgendaRoutes registers the shared Agenda & Tasks board and the
// writes behind it. It runs inside the authenticated group.
func registerAgendaRoutes(route *routing.Router) {
	route.Get("/erp/crm/agenda", agenda.CRM)
	route.Get("/erp/juridico/agenda", agenda.Law)
	route.Get("/erp/adm/agenda", agenda.ADM)

	route.Post("/erp/agenda/tasks", agenda.StoreTask)
	route.Put("/erp/agenda/tasks/{id}", agenda.UpdateTask)
	route.Delete("/erp/agenda/tasks/{id}", agenda.DestroyTask)
	route.Patch("/erp/agenda/tasks/{id}/status", agenda.MoveTask)

	route.Post("/erp/agenda/appointments", agenda.StoreAppointment)
	route.Put("/erp/agenda/appointments/{id}", agenda.UpdateAppointment)
	route.Delete("/erp/agenda/appointments/{id}", agenda.DestroyAppointment)
}
