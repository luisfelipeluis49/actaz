package publications

import (
	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	engine "github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	pubs "github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// DeadlineInput creates a deadline from a publication. The trigger is the
// availability date; the user confirms the length and the other fields, and
// ActaZ never creates a fatal date on its own.
type DeadlineInput struct {
	Title          string  `json:"title"`
	Kind           string  `json:"kind"`
	Length         *int    `json:"length"`
	Unit           string  `json:"unit"`
	DoubledReason  *string `json:"doubled_reason"`
	AssigneeID     *int64  `json:"assignee_id"`
	SoftOffsetDays *int    `json:"soft_offset_days"`
}

// Authorize sends guests to the login page before the form is validated.
func (DeadlineInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *DeadlineInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Title, rule.Required.Message("Informe o título do prazo."), rule.Max(255).Message(tooLong)),
		rule.Field(&f.Kind, rule.Required.Message("Selecione o tipo de prazo."), rule.In("procedural", "substantive").Message("Selecione o tipo de prazo.")),
		rule.Field(&f.Length, rule.Required.Message("Informe a duração do prazo."),
			rule.Min(1).Message("A duração deve ser de pelo menos 1."), rule.Max(engine.MaxLength).Message("A duração deve ser de no máximo 3650.")),
		rule.Field(&f.Unit, rule.Required.Message("Selecione a unidade."), rule.In("business_days", "days", "months", "years").Message("Selecione a unidade.")),
		rule.Field(&f.DoubledReason, rule.In("public_prosecutor", "public_treasury", "public_defender", "co_parties_distinct_counsel")),
		rule.Field(&f.SoftOffsetDays, rule.Required.Message("Informe a antecedência do prazo interno."),
			rule.Min(0).Message("A antecedência não pode ser negativa."), rule.Max(30).Message("A antecedência deve ser de no máximo 30 dias úteis.")),
	)
}

// StoreDeadline runs the engine from the publication's availability date.
func StoreDeadline(r *web.Request) *web.Response {
	row, err := manageable(r)
	if err == nil {
		err = auth.Authorize(r, policies.CreateDeadline())
	}
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[DeadlineInput]()
	if err == nil {
		err = storeDeadline(r, &row, in)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(showPath(row.ID)).With("status", "Prazo cadastrado a partir da publicação.")
}

func storeDeadline(r *web.Request, p *models.Publication, in DeadlineInput) error {
	if p.IsCancelled() {
		return refuse("title", "A publicação foi cancelada na fonte; não é possível gerar prazo a partir dela.")
	}
	if p.LegalCaseID == nil {
		return refuse("legal_case_id", "Vincule a publicação a um processo antes de gerar o prazo.")
	}
	c, err := legalcase.FindVisible(r, *p.LegalCaseID)
	if err == nil {
		err = checkAssignee(r, in.AssigneeID)
	}
	if err != nil {
		return err
	}

	return createFrom(r, p, c, in)
}

func checkAssignee(r *web.Request, id *int64) error {
	if id == nil {
		return nil
	}
	active, err := team.IsActiveMember(r, tenancy.FirmID(r), *id)
	if err != nil || active {
		return err
	}

	return refuse("assignee_id", "Selecione um responsável ativo do escritório.")
}

func createFrom(r *web.Request, p *models.Publication, c *models.LegalCase, in DeadlineInput) error {
	userID := models.CurrentUser(r).ID
	deadline, err := deadlinecalc.Create(r, c, &userID, deadlinecalc.New{Title: in.Title, AssigneeID: in.AssigneeID, Request: requestOf(p, c, in)})
	if err != nil {
		return err
	}
	link := models.PublicationDeadline{FirmID: p.FirmID, PublicationID: p.ID, DeadlineID: deadline.ID, CreatedByID: &userID}
	if err := model.Create(r, &link); err != nil {
		return err
	}
	if err := model.Update(r, p, map[string]any{"status": models.PublicationProcessed}); err != nil {
		return err
	}

	return record(r, "publication.deadline_created", p.ID, map[string]any{"deadline_id": deadline.ID, "legal_case_id": c.ID})
}

// requestOf counts from the availability date: the engine derives the
// publication date and the start day (CPC Art. 224 §§2º-3º; Lei 11.419/2006
// Art. 4º §§3º-4º).
func requestOf(p *models.Publication, c *models.LegalCase, in DeadlineInput) engine.Request {
	req := engine.Request{
		Kind: engine.Kind(in.Kind), TriggerKind: engine.Availability, TriggerDate: p.AvailabilityDate, Length: *in.Length,
		Unit: engine.LengthUnit(in.Unit), Court: deadlinecalc.CourtFor(pubs.RealCaseNumber(p), c), SoftOffsetDays: *in.SoftOffsetDays,
	}
	if in.DoubledReason != nil {
		req.DoubledReason = engine.DoubledReason(*in.DoubledReason)
	}

	return req
}
