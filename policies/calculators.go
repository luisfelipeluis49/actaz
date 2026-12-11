package policies

import (
	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/calculators"
)

// UseCalculators opens every legal calculator; a member without
// `calculadoras.usar` in the current firm gets 403 on every route.
func UseCalculators() auth.Ability[models.User] { return holds(calculators.UsePermission) }
