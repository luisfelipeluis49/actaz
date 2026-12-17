package siteassistant_test

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// forbiddenWords are the case and credential names an LLM path must never reference (#28).
var forbiddenWords = []string{
	"LegalCase", "legal_case", "CaseText", "CaseMember", "case_members", "CourtCredential",
	"court_credential", "crypt", "Deadline", "Task", "Appointment",
}

func TestLlmPathsCannotReachCaseOrCredentialData(t *testing.T) {
	t.Parallel()

	files, err := filepath.Glob("*.go")
	if err != nil || len(files) != 3 { // prompt.go, siteassistant.go and this test
		t.Fatalf("%d files in support/siteassistant (%v): add the new one to this guard", len(files), err)
	}
	for _, path := range files {
		if !strings.HasSuffix(path, "_test.go") {
			assertNoCaseData(t, path)
		}
	}
}

func assertNoCaseData(t *testing.T, path string) {
	t.Helper()

	source, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	for _, word := range forbiddenWords {
		if strings.Contains(string(source), word) {
			t.Errorf("%s references %s: LLM paths must not see case data (#28)", path, word)
		}
	}
}
