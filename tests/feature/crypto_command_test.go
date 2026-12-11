package feature_test

import (
	"testing"
)

func TestSealedRotateKeysCommandRotatesAndReportsPendingColumns(t *testing.T) {
	client, old, current := rotationClient(t, "aes-256-gcm")
	s := seed(t, client.Context(), old)

	client.Command("sealed:rotate-keys --dry-run").AssertSuccessful().AssertErrorOutputContains("simulação")
	assertOnlyPrevious(t, client.Context(), current, s)

	client.Command("sealed:rotate-keys").AssertSuccessful().
		AssertErrorOutputContains("valores recriptografados").
		AssertErrorOutputContains("ainda dependem do serviço")
	assertMoved(t, client.Context(), current, s)
	assertVaultMoved(t, client.Context(), current, s)
}

func TestSealedRotateKeysOutputNeverCarriesAValue(t *testing.T) {
	client, old, _ := rotationClient(t, "aes-256-cbc")
	seed(t, client.Context(), old)

	client.Command("sealed:rotate-keys").AssertSuccessful().
		AssertOutputMissing(secretText).AssertErrorOutputMissing(secretText).
		AssertErrorOutputMissing("TEST-ONLY")
}
