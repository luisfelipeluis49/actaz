package fees

import "github.com/luisfelipeluis49/actaz/models"

// assessSuccess covers the success-fee rules of CED arts. 48 to 50.
func assessSuccess(input *Input, mode Mode, area models.PracticeArea, bps *int64, result *Assessment) {
	if input.SuccessInMoney == nil || !*input.SuccessInMoney {
		result.add(Block, "success_in_money", "Confirme o pagamento dos honorários de êxito em dinheiro.", "CED, art. 50")
	}

	nonEconomic := mode == Exito && (area == models.AreaCriminal || (area == models.AreaFamilia && input.FamilyWithoutEconomicGain))
	successAmount(input, nonEconomic, bps, result)

	if within(input.SucumbenciaCents, 0, MaxCents) == nil {
		result.add(Block, "sucumbencia_estimate", "Informe a sucumbência estimada em reais, inclusive se for zero.", "CED, art. 50")
	}

	successModeration(area, bps, nonEconomic, result)
}

func successModeration(area models.PracticeArea, bps *int64, nonEconomic bool, result *Assessment) {
	if bps != nil && *bps > 3000 {
		result.add(Warn, "success_moderation", "O percentual de êxito supera 30%. Confirme a moderação dos honorários.", "CED, art. 49")
	}

	if (area == models.AreaPrevidenciario || area == models.AreaTrabalhista) && bps != nil && *bps > 2000 {
		result.add(Warn, "practice_moderation", "Revise a moderação dos honorários de êxito nesta área. A faixa usual de moderação é de 20% a 30%.", "CED, arts. 48–50; EOAB, art. 22")
	}

	if nonEconomic {
		result.add(Warn, "pure_success_ethics", "Atenção ética: prefira honorários fixos ou por etapa a êxito puro nesta matéria.", "CED, arts. 48–50; EOAB, art. 22")
	}
}

// successAmount is the success fee, a percentage of the benefit; a matter with
// no economic content may carry a zero benefit.
func successAmount(input *Input, nonEconomic bool, bps *int64, result *Assessment) {
	lowest := int64(1)
	if nonEconomic {
		lowest = 0
	}

	if benefit := within(input.BenefitCents, lowest, MaxCents); benefit != nil && bps != nil {
		success := percentage(*benefit, *bps)
		result.SuccessCents = &success
	}
}
