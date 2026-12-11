package fees

import (
	"fmt"

	"github.com/luisfelipeluis49/actaz/models"
)

// Assess applies the fee rules to input for a practice area. minimum is the
// seccional minimum fee when the firm configured one.
func Assess(input Input, area models.PracticeArea, minimum *int64) Assessment {
	result := Assessment{MinimumCents: minimum, Findings: []Finding{}}
	if input.Mode == nil {
		result.add(Block, "fee_mode", "Selecione a modalidade de honorários.", "CED, art. 48, § 1º")

		return result
	}

	mode := *input.Mode
	bps := within(input.PercentageBps, 1, 10_000)
	if mode.HasSuccessFee() {
		assessSuccess(&input, mode, area, bps, &result)
	}

	assessContract(&input, mode, bps, &result)

	return result
}

// assessContract prices the mode and applies the rules that need the price.
func assessContract(input *Input, mode Mode, bps *int64, result *Assessment) {
	contractual, ok := contractualFee(input, mode, bps, result.SuccessCents, result)
	if !ok {
		if result.Has("fee_mode") {
			return
		}

		result.add(Block, "fee_values", "Preencha os valores exigidos para a modalidade de honorários.", "CED, art. 48, § 1º")

		return
	}

	result.ContractualCents = &contractual
	proBono(input, mode, contractual, result)
	belowMinimum(input, contractual, result)
	if mode.HasSuccessFee() {
		quotaLitisLimit(input, contractual, result)
	}
}

// contractualFee is the fee of the chosen mode, false when a value it needs is
// missing or out of range. success is the computed success fee (nil when it
// could not be). Every mode has its own case: an unknown mode must never fall
// into another mode's price, so the default blocks and names the value.
func contractualFee(input *Input, mode Mode, bps, success *int64, result *Assessment) (int64, bool) {
	fixed := within(input.FixedCents, 0, MaxCents)

	switch mode {
	case Fixo:
		return valueOf(fixed)
	case PercentualSobreValorCausa:
		return claimPercentage(within(input.ClaimCents, 1, MaxCents), bps)
	case Exito:
		return valueOf(success)
	case PorHora, MensalPartido:
		return rateTimesUnits(fixed, within(input.Units, 1, MaxUnits))
	case Hibrido:
		return fixedPlusSuccess(fixed, success)
	default:
		return unknownMode(mode, result)
	}
}

// unknownMode blocks a mode this engine does not price, naming it in the
// message so the lawyer sees what the client sent.
func unknownMode(mode Mode, result *Assessment) (int64, bool) {
	message := fmt.Sprintf("Modalidade de honorários desconhecida: %q.", string(mode))
	result.add(Block, "fee_mode", message, "CED, art. 48, § 1º")

	return 0, false
}

func claimPercentage(claim, bps *int64) (int64, bool) {
	if claim == nil || bps == nil {
		return 0, false
	}

	return percentage(*claim, *bps), true
}

func rateTimesUnits(rate, units *int64) (int64, bool) {
	if rate == nil || units == nil {
		return 0, false
	}

	return *rate * *units, true
}

func fixedPlusSuccess(fixed, success *int64) (int64, bool) {
	if fixed == nil || *fixed <= 0 || success == nil {
		return 0, false
	}

	return *fixed + *success, true
}

// valueOf unwraps a money field, false when it is unset or out of range.
func valueOf(v *int64) (int64, bool) {
	if v == nil {
		return 0, false
	}

	return *v, true
}

// proBono covers CED art. 30 §1: pro bono work is a fixed fee of zero, and a
// zero fee without pro bono is a mistake unless a success fee follows.
func proBono(input *Input, mode Mode, contractual int64, result *Assessment) {
	switch {
	case input.ProBono && (mode != Fixo || contractual != 0):
		result.add(Block, "pro_bono_paid", "A atuação pro bono exige honorários fixos de valor zero.", "CED, art. 30, § 1º")
	case input.ProBono:
		result.add(Warn, "pro_bono", "Confirme a prestação gratuita, eventual e voluntária e o enquadramento do beneficiário.", "CED, art. 30, § 1º")
	case contractual == 0 && !mode.HasSuccessFee():
		result.add(Block, "fee_zero", "Informe honorários positivos ou indique atuação pro bono.", "CED, arts. 30 e 48")
	}
}

// belowMinimum is CED art. 48 §6: a fee under the seccional minimum asks for a
// review, except pro bono work.
func belowMinimum(input *Input, contractual int64, result *Assessment) {
	if result.MinimumCents != nil && contractual < *result.MinimumCents && !input.ProBono {
		result.add(Warn, "below_minimum", "Honorários abaixo do mínimo seccional. Confirme a análise de aviltamento.", "CED, art. 48, § 6º; EOAB, art. 58, V")
	}
}

// quotaLitisLimit is CED art. 50: contractual fee plus estimated sucumbência
// may not exceed half of the estimated economic benefit.
func quotaLitisLimit(input *Input, contractual int64, result *Assessment) {
	sucumbencia := within(input.SucumbenciaCents, 0, MaxCents)
	if input.BenefitCents == nil || sucumbencia == nil {
		return
	}

	combined := contractual + *sucumbencia
	result.CombinedCents = &combined
	if combined*2 > *input.BenefitCents {
		result.add(Block, "quota_litis_limit", "Honorários contratuais e sucumbência estimada excedem 50% do benefício econômico estimado.", "CED, art. 50")
	}
}
