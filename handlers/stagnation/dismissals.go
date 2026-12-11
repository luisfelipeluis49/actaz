package stagnation

import (
	"context"
	"database/sql"
	"errors"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/stagnation"
	"github.com/luisfelipeluis49/actaz/support/stallperiods"
)

// maxSnoozeDays is the longest snooze, in days from today.
const maxSnoozeDays = 730

// DismissalInput is the dismissal form: a reason and an optional snooze date.
type DismissalInput struct {
	Reason         string     `json:"reason"`
	DismissedUntil *date.Date `json:"dismissed_until"`
}

// Authorize sends guests to the login page before the form is validated.
func (DismissalInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *DismissalInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Reason, rule.Required.Message("Informe o motivo do descarte."), rule.Max(1000).Message("Use no máximo :max caracteres.")),
		rule.Field(&f.DismissedUntil).Invalid("Informe uma data válida."),
	)
}

// DismissedMeta is logged when an alert is dismissed.
type DismissedMeta struct {
	LegalCaseID    int64      `json:"legal_case_id"`
	DismissedUntil *date.Date `json:"dismissed_until"`
}

// findAlert is the firm's alert whose case the member may see, else a 404.
func findAlert(r *web.Request) (*models.StagnationAlert, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return nil, err
	}
	q, err := visibleAlerts(r)
	if err != nil {
		return nil, auth.DenyAsNotFound()
	}
	alert, err := q.WhereEq("id", id).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, auth.DenyAsNotFound()
	}

	return &alert, err
}

// Dismiss silences an open alert with a required reason and an optional snooze.
func Dismiss(r *web.Request) *web.Response {
	alert, err := findAlert(r)
	if err == nil {
		err = auth.Authorize(r, policies.DismissAlert(alert))
	}
	var in DismissalInput
	if err == nil {
		in, err = r.Validate[DismissalInput]()
	}
	if err != nil {
		return web.Fail(err)
	}
	if refusal := dismissal(r, alert, in); refusal != nil {
		return refusal
	}

	return web.Back().With("status", "Alerta descartado.")
}

func dismissal(r *web.Request, alert *models.StagnationAlert, in DismissalInput) *web.Response {
	if !alert.IsOpen() {
		return web.Invalid("reason", "Este alerta já foi descartado ou resolvido.")
	}
	if refusal := checkSnooze(r, in.DismissedUntil); refusal != nil {
		return refusal
	}
	if err := dismiss(r, alert, in); err != nil {
		return web.Fail(err)
	}

	return nil
}

// checkSnooze keeps the snooze date between tomorrow and 730 days from today.
func checkSnooze(ctx context.Context, until *date.Date) *web.Response {
	if until == nil {
		return nil
	}
	days := stallperiods.DaysBetween(stagnation.SaoPauloDate(date.Now(ctx)), *until)
	if days <= 0 {
		return web.Invalid("dismissed_until", "A data de retorno deve ser posterior a hoje.")
	}
	if days > maxSnoozeDays {
		return web.Invalid("dismissed_until", "A data de retorno deve estar em até 730 dias.")
	}

	return nil
}

func dismiss(r *web.Request, alert *models.StagnationAlert, in DismissalInput) error {
	user := models.CurrentUser(r)
	err := model.Update(r, alert, map[string]any{
		"status": models.AlertDismissed, "dismissed_by_id": user.ID, "dismissed_reason": strings.TrimSpace(in.Reason),
		"dismissed_until": in.DismissedUntil, "dismissed_at": date.Now(r).UTC(),
	})
	if err != nil {
		return err
	}
	_, err = models.RecordActivity(r, models.Activity{
		FirmID: &alert.FirmID, UserID: &user.ID, Action: "stagnation_alert.dismissed", SubjectType: models.StagnationAlertSubject,
		SubjectID: &alert.ID, Metadata: DismissedMeta{LegalCaseID: alert.LegalCaseID, DismissedUntil: in.DismissedUntil},
	})

	return err
}
