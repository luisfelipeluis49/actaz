package siteintake_test

import (
	"encoding/json"
	"os"
	"path/filepath"
	"runtime"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/siteintake"
)

// consentPath locates the bundled text from this file, not the working directory.
func consentPath(t *testing.T) string {
	t.Helper()

	_, file, _, ok := runtime.Caller(0)
	if !ok {
		t.Fatal("cannot locate the test file")
	}

	return filepath.Join(filepath.Dir(file), "..", "..", "resources", "consent", siteintake.ConsentTextVersion+".json")
}

func TestTheConsentVersionMatchesTheBundledText(t *testing.T) {
	t.Parallel()

	raw, err := os.ReadFile(consentPath(t))
	if err != nil {
		t.Fatal(err)
	}

	var text struct {
		Version string `json:"version"`
	}
	if err := json.Unmarshal(raw, &text); err != nil || text.Version != siteintake.ConsentTextVersion {
		t.Fatalf("version = %q (%v)", text.Version, err)
	}
}

func TestAnOptInNeedsTheCurrentTextVersion(t *testing.T) {
	t.Parallel()

	if siteintake.ValidateConsents(siteintake.Consents{Newsletter: true, TextVersion: "obsolete"}) == nil {
		t.Fatal("an opt-in under an old text was accepted")
	}

	if siteintake.ValidateConsents(siteintake.Consents{}) != nil ||
		siteintake.ValidateConsents(siteintake.Consents{SensitiveData: true, TextVersion: siteintake.ConsentTextVersion}) != nil {
		t.Fatal("a valid choice was refused")
	}
}

func TestOnlyOpportunityAreasAreSubjectAreas(t *testing.T) {
	t.Parallel()

	if siteintake.ValidateArea("not_a_practice_area") == nil || siteintake.ValidateArea("") != nil ||
		siteintake.ValidateArea("outro") != nil {
		t.Fatal("subject area check wrong")
	}
}
