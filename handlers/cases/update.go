package cases

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// UpdatedMeta names the changed fields, never their values (#28).
type UpdatedMeta struct {
	Fields []string `json:"fields"`
}

// StatusMeta is a status transition.
type StatusMeta struct {
	From string `json:"from"`
	To   string `json:"to"`
}

// routeCase loads the case of the route when the member may see it.
func routeCase(r *web.Request) (*models.LegalCase, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return nil, err
	}

	return legalcase.FindVisible(r, id)
}

// Update saves a case. Only a member who may manage sealed cases changes the
// sealed flag, and lifting the secrecy has its own flow.
func Update(r *web.Request) *web.Response {
	row, err := routeCase(r)
	if err == nil {
		err = auth.Authorize(r, policies.UpdateCase(row))
	}
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[CaseInput]()
	if err != nil {
		return web.Fail(err)
	}
	if refusal := saveCase(r, row, in); refusal != nil {
		return refusal
	}

	return web.Redirect(showPath(row.ID)).With("status", "Caso atualizado com sucesso.")
}

// saveCase checks the form against the case and writes it; the failure is the
// response to send.
func saveCase(r *web.Request, row *models.LegalCase, in CaseInput) *web.Response {
	sealed := sealedAfter(r, row, in)
	if row.IsSealed && !sealed {
		return web.Invalid("is_sealed", "Para retirar o sigilo, registre o levantamento no painel “Sigilo e credenciais” do processo.")
	}
	attrs, refusal := resolve(r, in, row.ResponsibleUserID)
	if refusal != nil {
		return refusal
	}
	if err := db.Transaction(r, func(ctx context.Context) error { return apply(ctx, r, row, attrs, sealed) }); err != nil {
		return web.Fail(err)
	}

	return nil
}

// sealedAfter is the sealed flag an update leaves: the form's for a member who
// may manage sealed cases, the stored one for everybody else.
func sealedAfter(r *web.Request, row *models.LegalCase, in CaseInput) bool {
	if tenancy.Can(r, policies.PermissionSealedManage) {
		return in.IsSealed
	}

	return row.IsSealed
}

func apply(ctx context.Context, r *web.Request, row *models.LegalCase, a attributes, sealed bool) error {
	before := *row
	if err := model.Update(ctx, row, planValues(a)); err != nil {
		return err
	}
	if err := legalcase.WriteText(ctx, row, a.Text, sealed); err != nil {
		return err
	}
	after, err := reload(ctx, row)
	if err != nil {
		return err
	}
	if err := finishCaseUpdate(ctx, r, &before, after, sealed); err != nil {
		return err
	}
	if err := cancelLinkedFollowUps(ctx, after.FirmID, after.ContactID); err != nil {
		return err
	}
	return logChanges(ctx, models.CurrentUser(r).ID, &before, after)
}

func finishCaseUpdate(ctx context.Context, r *web.Request, before, after *models.LegalCase, sealed bool) error {
	if err := afterWrite(ctx, r, before, after, sealed); err != nil {
		return err
	}

	return recomputeRetentionIfChanged(ctx, before, after)
}

func recomputeRetentionIfChanged(ctx context.Context, before, after *models.LegalCase) error {
	if before.Status == after.Status && !differ(before.ClosedOn, after.ClosedOn) {
		return nil
	}

	return vault.RecomputeCaseRetention(ctx, after.FirmID, after.ID, after.Status, after.ClosedOn)
}

func planValues(a attributes) db.Values {
	return db.Values{
		"case_type": a.CaseType, "status": a.Status, "court": a.Court, "court_unit": a.CourtUnit, "district": a.District,
		"state": a.State, "instance": a.Instance, "phase": a.Phase, "practice_area": a.PracticeArea,
		"cause_value_cents": a.CauseValueCents, "opened_on": a.OpenedOn, "closed_on": a.ClosedOn,
		"contact_id": a.ContactID, "responsible_user_id": a.ResponsibleUserID,
	}
}

// afterWrite runs what a changed client or seal flag asks for.
func afterWrite(ctx context.Context, r *web.Request, before, row *models.LegalCase, sealed bool) error {
	actor := models.CurrentUser(r).ID
	if differ(before.ContactID, row.ContactID) {
		if err := legalcase.ResetPortal(ctx, row); err != nil {
			return err
		}
	}
	if err := logSealing(ctx, row, actor, before.IsSealed, sealed); err != nil {
		return err
	}
	// Unsealing turned strict secrecy off (legalcase.WriteText).
	if before.StrictSeal && !row.StrictSeal {
		return record(ctx, row, actor, "legal_case.strict_seal_disabled", struct{}{})
	}

	return nil
}

// logSealing puts the sealing member on the allow-list and logs the flag change.
func logSealing(ctx context.Context, row *models.LegalCase, actor int64, was, sealed bool) error {
	if sealed && !was {
		if err := legalcase.AddInitialMembers(ctx, row, actor); err != nil {
			return err
		}
	}
	if sealed == was {
		return nil
	}

	return record(ctx, row, actor, sealingAction(sealed), struct{}{})
}

func sealingAction(sealed bool) string {
	if sealed {
		return "legal_case.sealed"
	}

	return "legal_case.unsealed"
}

var errGone = errors.New("cases: the case vanished during its update")

// logChanges records the changed field names and a status transition.
func logChanges(ctx context.Context, actor int64, before, after *models.LegalCase) error {
	if fields := changedFields(before, after); len(fields) > 0 {
		if err := record(ctx, after, actor, "legal_case.updated", UpdatedMeta{Fields: fields}); err != nil {
			return err
		}
	}
	if before.Status == after.Status {
		return nil
	}

	return record(ctx, after, actor, "legal_case.status_changed", StatusMeta{From: before.Status, To: after.Status})
}

func reload(ctx context.Context, c *models.LegalCase) (*models.LegalCase, error) {
	fresh, err := model.Query[models.LegalCase]().WhereEq("id", c.ID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, errGone
	}

	return &fresh, err
}
