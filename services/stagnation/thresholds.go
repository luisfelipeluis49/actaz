package stagnation

import (
	"context"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// Thresholds are the thresholds of one firm, resolved per case.
type Thresholds struct {
	Default   *int32
	Overrides map[string]int32
}

// ThresholdsFor loads the firm's rules.
func ThresholdsFor(ctx context.Context, firmID int64) (Thresholds, error) {
	rules, err := model.Query[models.StagnationRule]().WhereEq("firm_id", firmID).Get(ctx)
	if err != nil {
		return Thresholds{}, err
	}

	return ThresholdsOf(rules), nil
}

// ThresholdsOf resolves a list of rules.
func ThresholdsOf(rules []models.StagnationRule) Thresholds {
	t := Thresholds{Overrides: map[string]int32{}}
	for _, rule := range rules {
		if rule.PracticeArea == nil {
			days := rule.Days
			t.Default = &days
		} else {
			t.Overrides[*rule.PracticeArea] = rule.Days
		}
	}

	return t
}

// ForArea is the practice-area override when there is one, otherwise the firm
// default, otherwise nil (no alert).
func (t Thresholds) ForArea(area *string) *int32 {
	if area != nil {
		if days, ok := t.Overrides[*area]; ok {
			return &days
		}
	}

	return t.Default
}
