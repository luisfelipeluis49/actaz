package cases

import (
	"context"
	"net/http"
	"slices"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/agenda"
	"github.com/luisfelipeluis49/actaz/support/money"
)

const (
	staleOutcome  = "O desfecho deste processo foi alterado em outra aba. Recarregue a página e tente novamente."
	reloadMessage = "Recarregue a página e tente novamente."
)

var outcomes = []string{"procedente", "parcialmente_procedente", "improcedente", "acordo", "desistencia", "extinto_sem_merito", "outro"}

// OutcomeInput is the outcome form. It carries the revision the page was
// rendered with, so two tabs cannot overwrite each other.
type OutcomeInput struct {
	Revision      *int64     `json:"revision"`
	Outcome       *string    `json:"outcome"`
	OutcomeAt     *date.Date `json:"outcome_at"`
	OutcomeAmount *string    `json:"outcome_amount"`
}

// Authorize sends guests to the login page before the form is validated.
func (OutcomeInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules holds the pt-BR messages of the Rust form. A blank outcome clears it.
func (f *OutcomeInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Revision, rule.Required.Message(reloadMessage)),
		rule.Field(&f.Outcome, rule.In(outcomes...).Message("Escolha um desfecho válido.")),
		rule.Field(&f.OutcomeAt).Invalid("Informe uma data válida."),
		rule.Field(&f.OutcomeAmount, rule.Func(func(_ context.Context, field validation.Field) error { return checkAmount(f.OutcomeAmount, field) })),
	)
}

// lockedOutcome is the stored outcome, read under a row lock.
type lockedOutcome struct {
	Revision      int64      `db:"revision"`
	Outcome       *string    `db:"outcome"`
	OutcomeAt     *date.Date `db:"outcome_at"`
	OutcomeAmount *int64     `db:"outcome_amount_cents"`
}

// OutcomeMeta names the fields an outcome save changed, never their values.
type OutcomeMeta struct {
	Fields []string `json:"fields"`
}

// UpdateOutcome records how the case ended from the client's side. A stale
// revision is a 409; saving the same values changes nothing.
func UpdateOutcome(r *web.Request) *web.Response {
	row, err := routeCase(r)
	if err == nil {
		err = auth.Authorize(r, policies.UpdateCase(row))
	}
	var in OutcomeInput
	if err == nil {
		in, err = r.Validate[OutcomeInput]()
	}
	if err != nil {
		return web.Fail(err)
	}
	if refusal := storeOutcome(r, row, in); refusal != nil {
		return refusal
	}

	return web.Redirect(showPath(row.ID)).With("status", "Desfecho do processo salvo.")
}

func storeOutcome(r *web.Request, row *models.LegalCase, in OutcomeInput) *web.Response {
	next, refusal := outcomeOf(in, agenda.Today(r))
	if refusal != nil {
		return refusal
	}
	save := func(ctx context.Context) error { return saveOutcome(ctx, r, row, *in.Revision, next) }
	if err := db.Transaction(r, save); err != nil {
		return web.Fail(err)
	}

	return nil
}

// outcomeOf is the outcome to store: blank clears it with its date and amount.
func outcomeOf(in OutcomeInput, today date.Date) (lockedOutcome, *web.Response) {
	next := lockedOutcome{}
	if in.Outcome == nil || strings.TrimSpace(*in.Outcome) == "" {
		return next, nil
	}
	if in.OutcomeAt == nil {
		return next, web.Invalid("outcome_at", "Informe a data do desfecho.")
	}
	if in.OutcomeAt.After(today) {
		return next, web.Invalid("outcome_at", "A data não pode estar no futuro.")
	}
	next.Outcome, next.OutcomeAt = in.Outcome, in.OutcomeAt
	if in.OutcomeAmount != nil && strings.TrimSpace(*in.OutcomeAmount) != "" {
		cents, _ := money.ParseBRL(*in.OutcomeAmount)
		next.OutcomeAmount = &cents
	}

	return next, nil
}

// saveOutcome locks the row, compares the revision and writes what changed.
func saveOutcome(ctx context.Context, r *web.Request, row *models.LegalCase, expected int64, next lockedOutcome) error {
	rows, err := db.Select[lockedOutcome](ctx, `SELECT revision, outcome, outcome_at, outcome_amount_cents FROM legal_cases
		WHERE firm_id = ? AND id = ? FOR UPDATE`, row.FirmID, row.ID)
	if err != nil || len(rows) == 0 {
		return err
	}
	if rows[0].Revision != expected {
		return &web.Error{Status: http.StatusConflict, Message: staleOutcome}
	}
	fields := outcomeChanges(rows[0], next)
	if len(fields) == 0 {
		return nil
	}
	if err := writeOutcome(ctx, row, next); err != nil {
		return err
	}

	return record(ctx, row, models.CurrentUser(r).ID, "legal_case.outcome_updated", OutcomeMeta{Fields: fields})
}

func writeOutcome(ctx context.Context, row *models.LegalCase, next lockedOutcome) error {
	_, err := db.Exec(ctx, `UPDATE legal_cases SET outcome = ?, outcome_at = ?, outcome_amount_cents = ?,
		revision = revision + 1, updated_at = now() WHERE firm_id = ? AND id = ?`, next.Outcome, next.OutcomeAt, next.OutcomeAmount, row.FirmID, row.ID)

	return err
}

func outcomeChanges(old, next lockedOutcome) []string {
	var fields []string
	for _, c := range []change{
		{"outcome", differ(old.Outcome, next.Outcome)}, {"outcome_at", differ(old.OutcomeAt, next.OutcomeAt)},
		{"outcome_amount_cents", differ(old.OutcomeAmount, next.OutcomeAmount)},
	} {
		if c.differs {
			fields = append(fields, c.name)
		}
	}

	return slices.Clone(fields)
}
