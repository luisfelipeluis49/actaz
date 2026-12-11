package fees_test

import (
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/fees"
)

// An unknown mode must not be priced as Hibrido (it used to fall through).
func TestAnUnknownModeBlocksWithAFeeModeFindingNamingIt(t *testing.T) {
	t.Parallel()

	input := success(1000, 0)
	input.Mode = ptr(fees.Mode("xyz"))
	input.FixedCents = ptr(int64(500))
	result := fees.Assess(input, "civel", nil)

	if result.ContractualCents != nil || !result.Blocked() || !result.Has("fee_mode") || result.Has("fee_values") {
		t.Fatalf("unknown mode must only block with fee_mode: %+v", result)
	}

	if !strings.Contains(result.Findings[0].Message, `"xyz"`) {
		t.Fatalf("message must name the value: %q", result.Findings[0].Message)
	}
}

func TestOnlyExitoAndHibridoCarryASuccessFee(t *testing.T) {
	t.Parallel()

	for mode, want := range map[fees.Mode]bool{
		fees.Exito: true, fees.Hibrido: true, fees.Fixo: false,
		fees.PorHora: false, fees.MensalPartido: false, fees.PercentualSobreValorCausa: false,
	} {
		if mode.HasSuccessFee() != want {
			t.Errorf("%s.HasSuccessFee() = %v, want %v", mode, !want, want)
		}
	}
}

// MaxCents*MaxUnits is the largest product the engine returns; 1.2e15 stays
// below 2^53, so the browser still reads it exactly.
func TestTheExactBoundsOfRateTimesUnitsAreAcceptedAndOnePastIsNot(t *testing.T) {
	t.Parallel()

	priced := func(rate, units int64) fees.Assessment {
		input := fees.Input{Mode: ptr(fees.PorHora), FixedCents: ptr(rate), Units: ptr(units)}

		return fees.Assess(input, "civel", nil)
	}

	if got := priced(fees.MaxCents, fees.MaxUnits).ContractualCents; got == nil || *got != fees.MaxCents*fees.MaxUnits {
		t.Fatalf("MaxCents*MaxUnits = %v, want %d", got, fees.MaxCents*fees.MaxUnits)
	}

	for _, over := range []fees.Assessment{priced(fees.MaxCents+1, 1), priced(1, fees.MaxUnits+1)} {
		if over.ContractualCents != nil || !over.Has("fee_values") {
			t.Fatalf("one past the bound must block with fee_values: %+v", over)
		}
	}
}

func TestThePercentageOfTheLargestClaimDoesNotOverflow(t *testing.T) {
	t.Parallel()

	input := fees.Input{Mode: ptr(fees.PercentualSobreValorCausa), ClaimCents: ptr(fees.MaxCents), PercentageBps: ptr(int64(10_000))}
	if got := fees.Assess(input, "civel", nil).ContractualCents; got == nil || *got != fees.MaxCents {
		t.Fatalf("100%% of MaxCents = %v, want %d", got, fees.MaxCents)
	}
}
