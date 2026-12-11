package cases

import (
	"context"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

// LevelMeta is a confidentiality change: the levels and the reason, never text.
type LevelMeta struct {
	From   string  `json:"from"`
	To     string  `json:"to"`
	Reason *string `json:"reason"`
}

// rank orders the levels; a lower rank is a reduction.
func rank(level string) int {
	switch level {
	case models.LevelConfidential:
		return 1
	case models.LevelSealed:
		return 2
	default:
		return 0
	}
}

// UpdateConfidentiality moves an unsealed case between normal and confidential.
// A reduction needs a reason; a sealed case uses the lifting flow instead.
func UpdateConfidentiality(r *web.Request) *web.Response {
	row, err := routeCase(r)
	if err == nil {
		err = auth.Authorize(r, policies.UpdateCase(row))
	}
	var in LevelInput
	if err == nil {
		in, err = r.Validate[LevelInput]()
	}
	if err != nil {
		return web.Fail(err)
	}
	if refusal := changeLevel(r, row, in); refusal != nil {
		return refusal
	}

	return web.Redirect(showPath(row.ID)).With("status", "Nível de confidencialidade atualizado.")
}

// changeLevel validates and applies the new level. An unchanged level is a
// redirect without a status; a refusal or failure is the response to send.
func changeLevel(r *web.Request, row *models.LegalCase, in LevelInput) *web.Response {
	if refusal := refuseLevel(row, in); refusal != nil {
		return refusal
	}
	if in.ConfidentialityLevel == row.ConfidentialityLevel {
		return web.Redirect(showPath(row.ID))
	}
	err := db.Transaction(r, func(ctx context.Context) error {
		return setLevel(ctx, r, row, in.ConfidentialityLevel, trimmed(in.Reason))
	})
	if err != nil {
		return web.Fail(err)
	}

	return nil
}

// refuseLevel is the validation error of a level change, if any.
func refuseLevel(row *models.LegalCase, in LevelInput) *web.Response {
	if row.IsSealed {
		return web.Invalid("confidentiality_level", "Para alterar o sigilo de um processo em segredo de justiça, use o fluxo de levantamento de sigilo.")
	}
	if rank(in.ConfidentialityLevel) < rank(row.ConfidentialityLevel) && trimmed(in.Reason) == nil {
		return web.Invalid("reason", "Informe o motivo para reduzir o nível de confidencialidade.")
	}

	return nil
}

func trimmed(text *string) *string {
	if text == nil {
		return nil
	}
	clean := strings.TrimSpace(*text)
	if clean == "" {
		return nil
	}

	return &clean
}

func setLevel(ctx context.Context, r *web.Request, row *models.LegalCase, target string, reason *string) error {
	from := row.ConfidentialityLevel
	if err := model.Update(ctx, row, db.Values{"confidentiality_level": target}); err != nil {
		return err
	}
	actor := models.CurrentUser(r).ID
	if target == models.LevelConfidential {
		if err := legalcase.AddInitialMembers(ctx, row, actor); err != nil {
			return err
		}
	}

	return record(ctx, row, actor, "legal_case.confidentiality_changed", LevelMeta{From: from, To: target, Reason: reason})
}
