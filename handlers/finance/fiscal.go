package finance

import (
	"slices"

	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

var (
	legalForms = []string{"autonomo_pf", "sociedade", "sociedade_unipessoal"}
	regimes    = []string{"simples_nacional", "lucro_presumido", "lucro_real", "carne_leao"}
)

// FiscalInput validates PATCH /erp/financeiro/configuracoes.
type FiscalInput struct {
	LegalForm          string  `json:"legal_form"`
	TaxRegime          string  `json:"tax_regime"`
	RevenueRecognition *string `json:"revenue_recognition"`
}

// UpdateFiscalProfile handles PATCH /erp/financeiro/configuracoes.
func UpdateFiscalProfile(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageFinance()); err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[FiscalInput]()
	if err != nil {
		return web.Fail(err)
	}
	recognition, override, err := recognitionFor(in)
	if err != nil {
		return web.Fail(err)
	}
	err = svc.UpdateFiscalProfile(r, tenancy.FirmID(r), in.LegalForm, in.TaxRegime, recognition, override, models.CurrentUser(r).ID)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath)
}

func defaultRecognition(in FiscalInput) string {
	switch {
	case in.LegalForm == "autonomo_pf":
		return "caixa"
	case in.RevenueRecognition != nil:
		return *in.RevenueRecognition
	case in.TaxRegime == "lucro_real":
		return "competencia"
	}

	return "caixa"
}

// recognitionFor applies the Rust defaults: PF is always cash, lucro real defaults to accrual.
func recognitionFor(in FiscalInput) (string, bool, error) {
	if !slices.Contains(legalForms, in.LegalForm) || !slices.Contains(regimes, in.TaxRegime) {
		return "", false, httperr.Field("tax_regime", "Confira a forma jurídica, regime tributário e reconhecimento de receita.")
	}
	if (in.TaxRegime == "carne_leao") != (in.LegalForm == "autonomo_pf") {
		return "", false, httperr.Field("tax_regime", "Carnê-Leão só pode ser usado por advogado autônomo (PF).")
	}
	value := defaultRecognition(in)
	if value != "caixa" && value != "competencia" {
		return "", false, httperr.Field("revenue_recognition", "Selecione uma forma de reconhecimento válida.")
	}

	return value, in.RevenueRecognition != nil && in.LegalForm != "autonomo_pf", nil
}
