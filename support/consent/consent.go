// Package consent holds the versioned LGPD consent texts a lead agrees to and
// the hash recorded as evidence of the exact wording.
package consent

import (
	"crypto/sha256"
	_ "embed" // the texts ship inside the binary
	"encoding/hex"
	"encoding/json"
)

//go:embed 2026-12-04.v1.json
var bundled []byte

// Texts is the bundled wording per purpose, with its version.
type Texts struct {
	Version              string `json:"version"`
	ServiceSensitiveData string `json:"service_sensitive_data"`
	Newsletter           string `json:"newsletter"`
}

// WhatsappMessaging is the wording of the WhatsApp opt-in, which is not part
// of the versioned bundle.
const WhatsappMessaging = "Autorizo o escritório a enviar notificações e mensagens pelo WhatsApp. Posso revogar essa autorização a qualquer momento, sem custo."

// WhatsappInformative is the wording mirrored when the lead opts in by
// message.
const WhatsappInformative = "Autorizo o recebimento de mensagens informativas por WhatsApp."

// Current returns the bundled texts. The file is part of the build, so a parse
// failure is a programming error.
func Current() Texts {
	var texts Texts
	if err := json.Unmarshal(bundled, &texts); err != nil {
		panic("consent: bundled text is invalid: " + err.Error())
	}

	return texts
}

// Hash is the hex SHA-256 of a wording.
func Hash(text string) string {
	sum := sha256.Sum256([]byte(text))

	return hex.EncodeToString(sum[:])
}
