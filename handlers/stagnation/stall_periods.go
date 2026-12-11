package stagnation

import (
	"context"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/stagnation"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/stallperiods"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const (
	invalidDate = "Informe uma data válida."
	inFuture    = "A data não pode estar no futuro."
)

// StallPeriodsInput is the case page's "Prazos legais de paralisação" form.
type StallPeriodsInput struct {
	EnforcementKind            *string    `json:"enforcement_kind"`
	UnsuccessfulAttemptKnownOn *date.Date `json:"unsuccessful_attempt_known_on"`
	PrescriptionYears          *int32     `json:"prescription_years"`
	PlaintiffPendingSince      *date.Date `json:"plaintiff_pending_since"`
}

// Authorize sends guests to the login page before the form is validated.
func (StallPeriodsInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *StallPeriodsInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.EnforcementKind, rule.In(stallperiods.EnforcementKinds...).Message("Escolha um tipo de execução válido.")),
		rule.Field(&f.UnsuccessfulAttemptKnownOn).Invalid(invalidDate),
		rule.Field(&f.PrescriptionYears,
			rule.Min(stallperiods.MinPrescriptionYears).Message("O prazo de prescrição deve ser de pelo menos 1 ano."),
			rule.Max(stallperiods.MaxPrescriptionYears).Message("O prazo de prescrição deve ser de no máximo 20 anos.")),
		rule.Field(&f.PlaintiffPendingSince).Invalid(invalidDate),
	)
}

// StallMeta names the fields a save changed, never their values.
type StallMeta struct {
	Fields []string `json:"fields"`
}

// UpdateStallPeriods records the facts the statutory alerts read. The milestone
// and the prescription period only mean something for an enforcement. Changing
// them is bookkeeping, not movement of the case.
func UpdateStallPeriods(r *web.Request) *web.Response {
	id, err := r.PathInt("id")
	var row *models.LegalCase
	if err == nil {
		row, err = legalcase.FindVisible(r, id)
	}
	if err == nil {
		err = auth.Authorize(r, policies.UpdateCase(row))
	}
	var in StallPeriodsInput
	if err == nil {
		in, err = r.Validate[StallPeriodsInput]()
	}
	if err != nil {
		return web.Fail(err)
	}

	return saveStall(r, row, in)
}

func saveStall(r *web.Request, row *models.LegalCase, in StallPeriodsInput) *web.Response {
	if refusal := notInFuture(r, in); refusal != nil {
		return refusal
	}
	next := normalized(in)
	changed := changedFields(row, next)
	if len(changed) == 0 {
		return web.Back()
	}
	if err := writeStall(r, row, next, changed); err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Prazos legais de paralisação atualizados. Os alertas são revistos na próxima verificação diária.")
}

// normalized drops the milestone and the period when the case is no enforcement.
func normalized(in StallPeriodsInput) StallPeriodsInput {
	if in.EnforcementKind == nil || *in.EnforcementKind == "" {
		in.EnforcementKind, in.UnsuccessfulAttemptKnownOn, in.PrescriptionYears = nil, nil, nil
	}

	return in
}

// notInFuture refuses a milestone or a pending act dated after today (São Paulo).
func notInFuture(ctx context.Context, in StallPeriodsInput) *web.Response {
	today := stagnation.SaoPauloDate(date.Now(ctx))
	if in.UnsuccessfulAttemptKnownOn != nil && in.UnsuccessfulAttemptKnownOn.After(today) {
		return web.Invalid("unsuccessful_attempt_known_on", inFuture)
	}
	if in.PlaintiffPendingSince != nil && in.PlaintiffPendingSince.After(today) {
		return web.Invalid("plaintiff_pending_since", inFuture)
	}

	return nil
}

func changedFields(row *models.LegalCase, in StallPeriodsInput) []string {
	var changed []string
	for _, c := range []struct {
		name    string
		differs bool
	}{
		{"enforcement_kind", !equal(row.EnforcementKind, in.EnforcementKind)},
		{"unsuccessful_attempt_known_on", !equal(row.UnsuccessfulAttemptKnownOn, in.UnsuccessfulAttemptKnownOn)},
		{"prescription_years", !equal(row.PrescriptionYears, in.PrescriptionYears)},
		{"plaintiff_pending_since", !equal(row.PlaintiffPendingSince, in.PlaintiffPendingSince)},
	} {
		if c.differs {
			changed = append(changed, c.name)
		}
	}

	return changed
}

func equal[T comparable](a, b *T) bool {
	return (a == nil && b == nil) || (a != nil && b != nil && *a == *b)
}

func writeStall(r *web.Request, row *models.LegalCase, in StallPeriodsInput, changed []string) error {
	err := model.Update(r, row, map[string]any{
		"enforcement_kind": in.EnforcementKind, "unsuccessful_attempt_known_on": in.UnsuccessfulAttemptKnownOn,
		"prescription_years": in.PrescriptionYears, "plaintiff_pending_since": in.PlaintiffPendingSince,
	})
	if err != nil {
		return err
	}
	_, err = models.RecordActivity(r, models.Activity{
		FirmID: &row.FirmID, UserID: &models.CurrentUser(r).ID, Action: stagnation.StallPeriodsAction, SubjectType: "LegalCase",
		SubjectID: &row.ID, Metadata: StallMeta{Fields: changed},
	})

	return err
}

// DossierSection builds the case page's stall-periods section, only for a case
// the member may see (the caller loaded it with FindVisible).
func DossierSection(r *web.Request, row *models.LegalCase) (*pages.StallPeriods, error) {
	facts := stagnation.FactsOf(*row)
	alerts, err := openAlerts(r, row)
	if err != nil {
		return nil, err
	}
	notes := stallperiods.RegimeNotes(facts)
	if notes == nil {
		notes = []stallperiods.Note{}
	}

	return &pages.StallPeriods{
		EnforcementKind: row.EnforcementKind, UnsuccessfulAttemptKnownOn: row.UnsuccessfulAttemptKnownOn,
		PrescriptionYears: row.PrescriptionYears, PlaintiffPendingSince: row.PlaintiffPendingSince,
		EffectivePrescriptionYears: stallperiods.PrescriptionYears(facts), Dates: stallperiods.EnforcementDates(facts),
		Notes: notes, Alerts: alerts, CanManage: auth.Authorize(r, policies.UpdateCase(row)) == nil,
		Today: stagnation.SaoPauloDate(date.Now(r)),
	}, nil
}

func openAlerts(r *web.Request, row *models.LegalCase) ([]pages.StallAlert, error) {
	alerts := []pages.StallAlert{}
	if !tenancy.Can(r, policies.PermissionCasesView) {
		return alerts, nil
	}
	rows, err := model.Query[models.StagnationAlert]().WhereEq("firm_id", row.FirmID).WhereEq("legal_case_id", row.ID).
		WhereEq("status", models.AlertOpen).OrderBy("id").Get(r)
	for _, a := range rows {
		alerts = append(alerts, pages.StallAlert{
			ID: a.ID, Kind: a.Kind, Stage: a.Stage, LastMovementOn: a.LastMovementOn,
			DaysWithoutMovement: a.DaysWithoutMovement, LegalDate: a.LegalDate,
		})
	}

	return alerts, err
}
