package routes

import (
	"go.laravel.com/middleware"
	"go.laravel.com/routing"

	"github.com/luisfelipeluis49/actaz/handlers/invites"
	"github.com/luisfelipeluis49/actaz/handlers/members"
	"github.com/luisfelipeluis49/actaz/handlers/oabregistrations"
)

// registerPublicPlatformRoutes registers the PLATFORM pages that need no login.
func registerPublicPlatformRoutes(route *routing.Router) {
	throttle := middleware.ThrottlePerMinute(10).WithBucket("invite-accept")
	route.Get("/convites/{token}", invites.Show).Middleware(throttle)
	route.Post("/convites/{token}", invites.Store).Middleware(throttle)
}

// registerPlatformRoutes registers the team administration (users, invites,
// segregation of duties, access review and OAB registrations).
func registerPlatformRoutes(route *routing.Router) {
	route.Get("/adm/users", members.Index).Name("adm.users")
	route.Post("/adm/users/convites", members.Invite)
	route.Post("/adm/users/{member_id}/convite/reenviar", members.ResendInvite)
	route.Post("/adm/users/sod-overrides", members.RelaxSod)
	route.Delete("/adm/users/{first}/{second}", members.DeleteUsersChild)
	route.Get("/adm/users/revisao-acessos", members.ReviewIndex)
	route.Post("/adm/users/revisao-acessos", members.ReviewConfirm)
	route.Get("/adm/users/revisao-acessos.csv", members.ReviewCSV)
	route.Post("/adm/users/{member_id}/oab", oabregistrations.Store)
	route.Patch("/adm/oab/{id}", oabregistrations.Update)
	route.Delete("/adm/oab/{id}", oabregistrations.Destroy)
	registerMemberRoutes(route)
}

func registerMemberRoutes(route *routing.Router) {
	route.Post("/adm/users/{member_id}/suspender", members.Pause)
	route.Post("/adm/users/{member_id}/reativar", members.Resume)
	route.Patch("/adm/users/{member_id}", members.UpdateProfile)
	route.Patch("/adm/lead-distribution", members.UpdateDistribution)
	route.Patch("/adm/users/{member_id}/practice-areas", members.UpdatePracticeAreas)
}
