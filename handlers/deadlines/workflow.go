package deadlines

import (
	"fmt"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// AssignmentInput validates the assignee selection on POST /atribuicao.
type AssignmentInput struct {
	AssigneeID *int64 `json:"assignee_id"`
}

// Authorize checks base deadline view access before validation.
func (AssignmentInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ViewDeadlines())
}

// Rules requires a selected assignee.
func (in *AssignmentInput) Rules() validation.Rules {
	return validation.For(in,
		rule.Field(&in.AssigneeID, rule.Required.Message("Selecione o advogado responsável.")),
	)
}

// ReturnInput validates the return reason on POST /devolucao.
type ReturnInput struct {
	Reason string `json:"reason"`
}

// Authorize checks base deadline view access before validation.
func (ReturnInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ViewDeadlines())
}

// Rules requires a non-trivial return reason.
func (in *ReturnInput) Rules() validation.Rules {
	return validation.For(in,
		rule.Field(&in.Reason,
			rule.Required.Message("Informe o motivo da devolução."),
			rule.Min(5).Message("Descreva o motivo com pelo menos 5 caracteres."),
			rule.Max(1000).Message("Use no máximo 1000 caracteres."),
		),
	)
}

// DoubleCheckInput validates the confirmation checkbox on POST /conclusao.
type DoubleCheckInput struct {
	ProofMatches bool `json:"proof_matches"`
}

// Authorize checks base deadline view access before validation.
func (DoubleCheckInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ViewDeadlines())
}

// Rules requires explicit confirmation that the proof matches the deadline.
func (in *DoubleCheckInput) Rules() validation.Rules {
	return validation.For(in,
		rule.Field(&in.ProofMatches, rule.Accepted.Message("Confirme que o comprovante corresponde a este prazo.")),
	)
}

// Assign assigns or reassigns the lawyer responsible for a deadline.
func Assign(r *web.Request) *web.Response {
	d, c, err := authorizeDeadlineAction(r, policies.WorkDeadline())
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[AssignmentInput]()
	if err != nil {
		return web.Fail(err)
	}
	updated, err := deadlinecalc.Assign(r, d.FirmID, d.ID, &c, models.CurrentUser(r).ID, *in.AssigneeID)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(detailPath(updated.ID)).With("status", "Responsável atribuído.")
}

// Start marks an assigned deadline as in progress by its assignee.
func Start(r *web.Request) *web.Response {
	d, _, err := authorizeDeadlineAction(r, policies.WorkDeadline())
	if err != nil {
		return web.Fail(err)
	}
	updated, err := deadlinecalc.Start(r, d.FirmID, d.ID, models.CurrentUser(r).ID)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(detailPath(updated.ID)).With("status", "Trabalho iniciado.")
}

// Complete double-checks a filed deadline and marks it cumprido.
func Complete(r *web.Request) *web.Response {
	d, _, err := authorizeDeadlineAction(r, policies.DoubleCheckDeadline())
	if err != nil {
		return web.Fail(err)
	}
	if _, err := r.Validate[DoubleCheckInput](); err != nil {
		return web.Fail(err)
	}
	updated, err := deadlinecalc.Approve(r, d.FirmID, d.ID, models.CurrentUser(r).ID)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(detailPath(updated.ID)).With("status", "Conferência registrada: prazo cumprido.")
}

// Return sends a filed deadline back to in_progress with a reason.
func Return(r *web.Request) *web.Response {
	d, _, err := authorizeDeadlineAction(r, policies.DoubleCheckDeadline())
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[ReturnInput]()
	if err != nil {
		return web.Fail(err)
	}
	updated, err := deadlinecalc.ReturnToWork(r, d.FirmID, d.ID, models.CurrentUser(r).ID, strings.TrimSpace(in.Reason))
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(detailPath(updated.ID)).With("status", "Protocolo devolvido para correção.")
}

func authorizeDeadlineAction(r *web.Request, ability auth.Ability[models.User]) (models.Deadline, models.LegalCase, error) {
	if err := auth.Authorize(r, policies.ViewDeadlines()); err != nil {
		return models.Deadline{}, models.LegalCase{}, err
	}
	id, err := r.PathInt("id")
	if err != nil {
		return models.Deadline{}, models.LegalCase{}, httperr.NotFound()
	}
	d, c, err := deadlinecalc.FindVisible(r, id)
	if err != nil {
		return models.Deadline{}, models.LegalCase{}, err
	}

	return d, c, auth.Authorize(r, ability)
}

func detailPath(id int64) string {
	return fmt.Sprintf("/erp/juridico/prazos/%d", id)
}
