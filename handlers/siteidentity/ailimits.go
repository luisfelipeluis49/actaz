package siteidentity

import (
	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/agentrouting"
	"github.com/luisfelipeluis49/actaz/support/sitesettings"
)

// AILimitsForm is POST /adm/site-identity/{firm_id}/ai-limits.
type AILimitsForm struct {
	MaxTier                  string  `json:"max_tier"`
	MonthlyTokenBudget       *int64  `json:"monthly_token_budget"`
	ClassifierEnabled        *bool   `json:"classifier_enabled"`
	TransferSettingsRevision *uint64 `json:"transfer_settings_revision"`
}

// Authorize sends guests to the login page before the form is validated.
func (AILimitsForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules requires the maximum tier.
func (f *AILimitsForm) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.MaxTier, rule.Required.Message(sitesettings.MsgAIMaxTierRequired)))
}

// change validates the tier and the budget.
func (f AILimitsForm) change() (sitesettings.AILimits, *sitesettings.Refusal) {
	tier, ok := agentrouting.ParseTier(f.MaxTier)
	if !ok {
		return sitesettings.AILimits{}, &sitesettings.Refusal{Field: "max_tier", Message: sitesettings.MsgAIMaxTierInvalid}
	}

	budget, refusal := f.budget()

	return sitesettings.AILimits{
		MaxTier: agentrouting.TierLabel(tier), MonthlyBudget: budget,
		ClassifierEnabled: f.ClassifierEnabled != nil && *f.ClassifierEnabled, Revision: f.TransferSettingsRevision,
	}, refusal
}

func (f AILimitsForm) budget() (*uint64, *sitesettings.Refusal) {
	switch value := f.MonthlyTokenBudget; {
	case value == nil:
		return nil, nil
	case *value > sitesettings.MaxMonthlyTokenBudget:
		return nil, &sitesettings.Refusal{Field: "monthly_token_budget", Message: sitesettings.MsgAIBudgetTooLarge}
	case *value < 0:
		return nil, &sitesettings.Refusal{Field: "monthly_token_budget", Message: sitesettings.MsgAIBudgetNegative}
	default:
		budget := uint64(*value)

		return &budget, nil
	}
}

// AILimits is the only way the firm's AI limits change.
func AILimits(r *web.Request) *web.Response {
	firmID, denied := authorizeFirm(r, "max_tier", "monthly_token_budget", "classifier_enabled", "transfer_settings_revision")
	if denied != nil {
		return denied
	}

	form, err := r.Validate[AILimitsForm]()
	if err != nil {
		return web.Fail(err)
	}

	change, refusal := form.change()
	if refusal == nil {
		refusal, err = sitesettings.SetAILimits(r, firmID, models.CurrentUser(r).ID, change)
	}

	return respond(refusal, err, sitesettings.MsgSaved)
}
