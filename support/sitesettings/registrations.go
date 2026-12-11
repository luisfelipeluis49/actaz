package sitesettings

import (
	"slices"
	"strings"
	"unicode"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/oab"
)

const maxRegistrations = 10

// ParseRegistrations reads one "UF number" registration per line, dropping
// duplicates. A bad line or more than ten registrations is a refusal.
func ParseRegistrations(text string) ([]models.OabRegistration, *Refusal) {
	registrations := []models.OabRegistration{}

	for _, line := range nonEmptyLines(text) {
		registration, ok := parseRegistration(line)
		if !ok {
			return nil, &Refusal{Field: "registrations", Message: MsgOABFormat}
		}

		if registrations = appendUnique(registrations, registration); len(registrations) > maxRegistrations {
			return nil, &Refusal{Field: "registrations", Message: MsgOABLimit}
		}
	}

	return registrations, nil
}

// nonEmptyLines are the trimmed lines of text that hold something.
func nonEmptyLines(text string) []string {
	var lines []string

	for _, line := range strings.Split(text, "\n") {
		if line = strings.TrimSpace(line); line != "" {
			lines = append(lines, line)
		}
	}

	return lines
}

func parseRegistration(line string) (models.OabRegistration, bool) {
	split := strings.IndexFunc(line, unicode.IsSpace)
	if split < 0 {
		return models.OabRegistration{}, false
	}

	state, number := oab.NormalizeSection(line[:split]), oab.NormalizeNumber(line[split:])

	return models.OabRegistration{State: state, Number: number}, state != "" && number != ""
}

func appendUnique(list []models.OabRegistration, item models.OabRegistration) []models.OabRegistration {
	if slices.Contains(list, item) {
		return list
	}

	return append(list, item)
}
