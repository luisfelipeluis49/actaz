package sitesettings

import (
	"context"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

// MaxMonthlyTokenBudget is the largest monthly token budget a firm may set.
const MaxMonthlyTokenBudget int64 = 1_000_000_000_000

// Messages of the AI limits.
const (
	MsgAIMaxTierRequired = "Selecione o nível máximo de modelo permitido."
	MsgAIMaxTierInvalid  = "Nível máximo de modelo inválido."
	MsgAIBudgetTooLarge  = "O orçamento mensal de tokens não pode exceder 1.000.000.000.000."
	MsgAIBudgetNegative  = "O orçamento mensal de tokens deve ser maior ou igual a zero."
	MsgAILimitsStale     = "As configurações de IA do escritório foram alteradas em outra aba. Recarregue a página."
)

// AILimits is the validated change of the firm's AI limits.
type AILimits struct {
	MaxTier           string
	MonthlyBudget     *uint64
	ClassifierEnabled bool
	Revision          *uint64
}

type aiLimitsAudit struct {
	Kind              string  `json:"kind"`
	MaxTier           string  `json:"max_tier"`
	MonthlyBudget     *uint64 `json:"monthly_token_budget"`
	ClassifierEnabled bool    `json:"classifier_enabled"`
}

// SetAILimits stores the firm's AI limits on the locked row. The revision the
// page showed must still be current, and a save bumps it.
func SetAILimits(ctx context.Context, firmID, userID int64, change AILimits) (refusal *Refusal, err error) {
	err = db.Transaction(ctx, func(ctx context.Context) error {
		firm, err := lockFirm(ctx, firmID)
		if err != nil {
			return err
		}

		identity := firm.SiteIdentity()
		if change.Revision == nil || *change.Revision != identity.TransferSettingsRevision {
			refusal = &Refusal{Field: "ai_limits", Message: MsgAILimitsStale}

			return nil
		}

		return store(ctx, firmID, userID, change.applyTo(ctx, identity, userID), "firm.ai_limits_updated", change.audit())
	})

	return
}

// applyTo records the limits, the confirmation and the new revision on the identity.
func (c AILimits) applyTo(ctx context.Context, identity models.PublicSiteIdentity, userID int64) models.PublicSiteIdentity {
	today := date.Now(ctx).In(sao()).Format("2006-01-02")
	identity.AIMaxTier, identity.AIMonthlyTokenBudget = &c.MaxTier, c.MonthlyBudget
	identity.AIClassifierEnabled = c.ClassifierEnabled
	identity.AILimitsConfirmedOn, identity.AILimitsConfirmedBy = &today, &userID
	identity.TransferSettingsRevision++

	return identity
}

func (c AILimits) audit() aiLimitsAudit {
	return aiLimitsAudit{Kind: "ai_limits_updated", MaxTier: c.MaxTier, MonthlyBudget: c.MonthlyBudget, ClassifierEnabled: c.ClassifierEnabled}
}
