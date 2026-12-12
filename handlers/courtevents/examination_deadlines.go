package courtevents

import (
	"go.laravel.com/date"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	engine "github.com/luisfelipeluis49/actaz/support/deadlines"
)

// ExaminationDeadlineInput derives a deadline from an expert examination
// (Art. 465 §1º and Art. 477 §1º CPC, #30): the user dates the intimation that
// starts it, never the order or the filing.
type ExaminationDeadlineInput struct {
	DeadlineFields
	TriggerKind   string     `json:"trigger_kind"`
	TriggerDate   *date.Date `json:"trigger_date"`
	DoubledReason *string    `json:"doubled_reason"`
}

// Authorize sends only managers on to validation.
func (ExaminationDeadlineInput) Authorize(r *web.Request) error { return authorizeManage(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *ExaminationDeadlineInput) Rules() validation.Rules {
	fields := append(f.rules(examinationRuleCodes()),
		rule.Field(&f.TriggerKind, rule.Required.Message("Selecione o marco inicial."), rule.In(triggerKinds()...).Message("Selecione o marco inicial.")),
		rule.Field(&f.TriggerDate, rule.Required.Message("Informe a data da intimação.")),
		rule.Field(&f.DoubledReason, rule.In("public_prosecutor", "public_treasury", "public_defender", "co_parties_distinct_counsel")),
	)

	return validation.For(f, fields...)
}

func examinationRuleCodes() []string {
	codes := make([]string, 0, len(models.ExaminationRules))
	for _, rule := range models.ExaminationRules {
		codes = append(codes, rule.Code)
	}

	return codes
}

func triggerKinds() []string {
	return []string{
		string(engine.Availability), string(engine.Publication), string(engine.Intimation), string(engine.TacitElectronic),
		string(engine.Manual), string(engine.ElectronicCitationConfirmed), string(engine.BackwardFromEvent),
	}
}

// StoreExaminationDeadline derives a 15-business-day deadline from the
// examination. The rule fixes the length, the kind and the citation; the engine
// computes every date (AGENTS.md rule 5).
func StoreExaminationDeadline(r *web.Request) *web.Response {
	if err := authorizeDeadline(r); err != nil {
		return web.Fail(err)
	}
	exam, err := findExamination(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[ExaminationDeadlineInput]()
	if err == nil {
		err = storeExaminationDeadline(r, exam, in)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Prazo da perícia cadastrado.")
}

func storeExaminationDeadline(r *web.Request, exam models.ExpertExamination, in ExaminationDeadlineInput) error {
	c, err := findCase(r, exam.LegalCaseID)
	if err != nil {
		return err
	}
	rule, ok := models.ExaminationRuleFor(in.Rule)
	if !ok {
		return refuse("rule", msgRule)
	}
	court, err := courtOf(in.CourtRef, c)
	if err == nil {
		err = checkAssignee(r, in.AssigneeID)
	}
	if err != nil {
		return err
	}

	return derived{c: c, fields: in.DeadlineFields, basis: rule.LegalBasis, request: derivedRequest(in, rule, court),
		actor: models.CurrentUser(r).ID, audit: audit{"expert_examination.deadline_created", subjectExamination, rule.Code, exam.ID}}.create(r)
}

func derivedRequest(in ExaminationDeadlineInput, rule models.ExaminationRule, court courtref.Ref) engine.Request {
	req := engine.Request{
		Kind: engine.Procedural, TriggerKind: engine.TriggerKind(in.TriggerKind), TriggerDate: *in.TriggerDate,
		Length: rule.Length, Unit: engine.BusinessDays, Court: court, SoftOffsetDays: *in.SoftOffsetDays,
	}
	if in.DoubledReason != nil {
		req.DoubledReason = engine.DoubledReason(*in.DoubledReason)
	}

	return req
}
