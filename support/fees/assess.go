package fees

// Assess applies the fee rules to input for a practice area. minimum is the
// seccional minimum fee when the firm configured one.
func Assess(input Input, practiceArea string, minimum *int64) Assessment {
	result := Assessment{MinimumCents: minimum, Findings: []Finding{}}
	if input.Mode == nil {
		result.add(Block, "fee_mode", "Selecione a modalidade de honorários.", "CED, art. 48, § 1º")

		return result
	}

	mode := *input.Mode
	bps := within(input.PercentageBps, 1, 10_000)
	hasSuccess := mode == Exito || mode == Hibrido
	if hasSuccess {
		assessSuccess(&input, mode, practiceArea, bps, &result)
	}

	assessContract(&input, mode, bps, &result)

	return result
}

// assessContract prices the mode and applies the rules that need the price.
func assessContract(input *Input, mode Mode, bps *int64, result *Assessment) {
	contractual, ok := contractualFee(input, mode, bps, result)
	if !ok {
		result.add(Block, "fee_values", "Preencha os valores exigidos para a modalidade de honorários.", "CED, art. 48, § 1º")

		return
	}

	result.ContractualCents = &contractual
	hasSuccess := mode == Exito || mode == Hibrido
	proBonoAndMinimum(input, mode, contractual, hasSuccess, result)
	if hasSuccess {
		quotaLitisLimit(input, contractual, result)
	}
}

// contractualFee is the fee of the chosen mode, false when a value it needs is
// missing or out of range.
func contractualFee(input *Input, mode Mode, bps *int64, result *Assessment) (int64, bool) {
	fixed := within(input.FixedCents, 0, MaxCents)

	switch mode {
	case Fixo:
		return deref(fixed)
	case PercentualSobreValorCausa:
		return claimPercentage(within(input.ClaimCents, 1, MaxCents), bps)
	case Exito:
		return deref(result.SuccessCents)
	case PorHora, MensalPartido:
		return rateTimesUnits(fixed, within(input.Units, 1, MaxUnits))
	}

	return fixedPlusSuccess(fixed, result.SuccessCents)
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

func deref(v *int64) (int64, bool) {
	if v == nil {
		return 0, false
	}

	return *v, true
}

// proBonoAndMinimum covers CED art. 30 §1 (pro bono) and art. 48 §6 (minimum).
func proBonoAndMinimum(input *Input, mode Mode, contractual int64, hasSuccess bool, result *Assessment) {
	switch {
	case input.ProBono && (mode != Fixo || contractual != 0):
		result.add(Block, "pro_bono_paid", "A atuação pro bono exige honorários fixos de valor zero.", "CED, art. 30, § 1º")
	case input.ProBono:
		result.add(Warn, "pro_bono", "Confirme a prestação gratuita, eventual e voluntária e o enquadramento do beneficiário.", "CED, art. 30, § 1º")
	case contractual == 0 && !hasSuccess:
		result.add(Block, "fee_zero", "Informe honorários positivos ou indique atuação pro bono.", "CED, arts. 30 e 48")
	}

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
