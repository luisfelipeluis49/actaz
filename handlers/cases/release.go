package cases

import (
	"context"
	"errors"
	"net/http"

	"go.laravel.com/db"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/sod"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

type managerRow struct {
	ID int64 `db:"id"`
}

// Release unseals a case whose secrecy was lifted and opens it to the whole
// firm, after the member confirmed. The text goes back to the plain columns, the
// allow-list rows are kept (so sealing again restores them) and the decision
// stays encrypted.
func Release(r *web.Request) *web.Response {
	row, err := liftable(r)
	if err == nil {
		_, err = r.Validate[ReleaseInput]()
	}
	if err == nil && row.SecrecyLiftedOn == nil {
		err = &web.Error{Status: http.StatusConflict}
	}
	if err == nil {
		err = separated(r, row)
	}
	if err == nil {
		err = db.Transaction(r, func(ctx context.Context) error { return unseal(ctx, r, row) })
	}
	if err != nil {
		return refused(err)
	}

	return web.Back().With("status", "Processo liberado para todo o escritório.")
}

// refused turns a segregation-of-duties refusal into a validation error and
// leaves every other failure as it is.
func refused(err error) *web.Response {
	if errors.Is(err, sod.ErrRefused) {
		return web.Invalid("sod", err.Error())
	}

	return web.Fail(err)
}

// separated applies the segregation of duties when another member could have
// released the case: whoever recorded the lifting may not release it.
func separated(r *web.Request, row *models.LegalCase) error {
	actor := models.CurrentUser(r).ID
	rows, err := db.Select[managerRow](r, `SELECT fu.id FROM firm_user fu
		JOIN profile_permission pp ON pp.profile_id = fu.profile_id
		JOIN permissions p ON p.id = pp.permission_id
		WHERE fu.firm_id = ? AND fu.user_id <> ? AND fu.active = true AND fu.status = 'ativo' AND fu.removed_at IS NULL
		AND p.key = 'law.cases.sealed.manage' LIMIT 1`, tenancy.FirmID(r), actor)
	if err != nil || len(rows) == 0 {
		return err
	}

	return sod.Enforce(r, tenancy.FirmID(r), actor, row.SecrecyLiftedByUserID, sod.SecrecyLiftDecide, subjectCase, row.ID)
}

func unseal(ctx context.Context, r *web.Request, row *models.LegalCase) error {
	actor, wasStrict := models.CurrentUser(r).ID, row.StrictSeal
	if err := legalcase.Unseal(ctx, row); err != nil {
		return err
	}
	for _, action := range []string{"legal_case.unsealed", "legal_case.released"} {
		if err := record(ctx, row, actor, action, struct{}{}); err != nil {
			return err
		}
	}
	if !wasStrict {
		return nil
	}

	return record(ctx, row, actor, "legal_case.strict_seal_disabled", struct{}{})
}
