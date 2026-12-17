package webhooks

import (
	"strings"
	"testing"
)

func TestTheCallbackSecretIsNeverInTheLoggedTarget(t *testing.T) {
	logged := RedactedTarget("/webhooks/assinaturas/zapsign", "secret=abc123")
	if strings.Contains(logged, "abc123") || strings.Contains(logged, "secret") {
		t.Fatalf("callback secret leaked into logged target: %s", logged)
	}
	if logged != "/webhooks/assinaturas/zapsign?[redacted]" {
		t.Fatalf("unexpected logged target: %s", logged)
	}
}
