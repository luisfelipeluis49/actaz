package courtevents

import (
	"time"

	"go.laravel.com/date"
	"go.laravel.com/validation"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	engine "github.com/luisfelipeluis49/actaz/support/deadlines"
)

// HearingDeadlineInput creates a deadline counted backwards from a hearing
// (Arts. 334 §5º, 455 §1º and 477 caput and §4º CPC; #103, F4).
type HearingDeadlineInput struct{ DeadlineFields }

// Authorize sends only managers on to validation.
func (HearingDeadlineInput) Authorize(r *web.Request) error { return authorizeManage(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *HearingDeadlineInput) Rules() validation.Rules {
	return validation.For(f, f.rules(hearingRuleCodes())...)
}

func hearingRuleCodes() []string {
	codes := make([]string, 0, len(models.HearingRules))
	for _, rule := range models.HearingRules {
		codes = append(codes, rule.Code)
	}

	return codes
}

// StoreHearingDeadline counts a deadline back from the hearing's local day.
// Always an explicit user action: the rule fixes the length and the citation,
// the engine counts (AGENTS.md rule 5).
func StoreHearingDeadline(r *web.Request) *web.Response {
	if err := authorizeDeadline(r); err != nil {
		return web.Fail(err)
	}
	hearing, err := findHearing(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[HearingDeadlineInput]()
	if err == nil {
		err = storeHearingDeadline(r, hearing, in)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Prazo da audiência cadastrado.")
}

func storeHearingDeadline(r *web.Request, h models.Hearing, in HearingDeadlineInput) error {
	c, err := findCase(r, h.LegalCaseID)
	if err != nil {
		return err
	}
	rule, err := applicableRule(h, in.Rule)
	if err != nil {
		return err
	}
	if err := checkAssignee(r, in.AssigneeID); err != nil {
		return err
	}
	req, err := backwardRequest(r, h, c, rule, in.DeadlineFields)
	if err != nil {
		return err
	}

	return derived{c: c, fields: in.DeadlineFields, basis: rule.LegalBasis, request: req, actor: models.CurrentUser(r).ID,
		audit: audit{"hearing.deadline_created", subjectHearing, rule.Code, h.ID}}.create(r)
}

// applicableRule is the rule the hearing's type and status allow.
func applicableRule(h models.Hearing, code string) (models.HearingRule, error) {
	rule, ok := models.HearingRuleFor(code)
	if !ok {
		return rule, refuse("rule", msgRule)
	}
	if rule.HearingType != h.HearingType {
		return rule, refuse("rule", "Este prazo não se aplica a este tipo de audiência.")
	}
	if h.Status == models.HearingCancelled {
		return rule, refuse("rule", "A audiência foi cancelada: não há prazo a contar dela.")
	}

	return rule, nil
}

// backwardRequest counts from the hearing's day where the court sits (CPC Art.
// 213 parágrafo único; #103, G1), not from its UTC date.
func backwardRequest(r *web.Request, h models.Hearing, c *models.LegalCase, rule models.HearingRule, f DeadlineFields) (engine.Request, error) {
	court, err := courtOf(f.CourtRef, c)
	if err != nil {
		return engine.Request{}, err
	}
	zoneName, err := models.TimeZoneFor(r, court)
	if err != nil {
		return engine.Request{}, err
	}
	loc, err := time.LoadLocation(zoneName)
	if err != nil {
		return engine.Request{}, err
	}

	return engine.Request{
		Kind: engine.Procedural, TriggerKind: engine.BackwardFromEvent, TriggerDate: date.Of(h.StartsAt.In(loc)),
		Length: rule.Length, Unit: engine.BusinessDays, Court: court, SoftOffsetDays: *f.SoftOffsetDays,
	}, nil
}
