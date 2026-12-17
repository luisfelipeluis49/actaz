package piiredaction_test

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// Structural guards for the PII redaction gate (#213, ADR 0075), the Go form
// of tests/llm_redaction_guard.rs: they read the source tree.

const repoRoot = "../.."

// goSources lists the non-test Go files under dir (relative to the repo root).
func goSources(t *testing.T, dir string) map[string]string {
	t.Helper()
	files := map[string]string{}
	err := filepath.WalkDir(filepath.Join(repoRoot, dir), func(path string, entry os.DirEntry, err error) error {
		if err != nil || entry.IsDir() || !strings.HasSuffix(path, ".go") || strings.HasSuffix(path, "_test.go") {
			return err
		}
		body, readErr := os.ReadFile(path)
		rel, _ := filepath.Rel(repoRoot, path)
		files[filepath.ToSlash(rel)] = string(body)

		return readErr
	})
	if err != nil || len(files) == 0 {
		t.Fatalf("no sources under %s: %v", dir, err)
	}

	return files
}

var loggingCalls = []string{
	"log.Print", "log.Fatal", "log.Panic", "log.New", "slog.", "fmt.Print", "fmt.Fprint", "println(", "\"log\"", "\"log/slog\"",
}

func assertNoLogging(t *testing.T, dir string) {
	t.Helper()
	for rel, body := range goSources(t, dir) {
		for _, banned := range loggingCalls {
			if strings.Contains(body, banned) {
				t.Errorf("%s must not log (%s): prompts and responses never reach logs", rel, banned)
			}
		}
	}
}

func TestTheGateNeverLogsOrPrints(t *testing.T) {
	t.Parallel()
	assertNoLogging(t, "services/piiredaction")
}

func TestTheMapCannotBeFormattedClonedOrSerialised(t *testing.T) {
	t.Parallel()
	for rel, body := range goSources(t, "services/piiredaction") {
		for _, method := range []string{") String()", ") GoString()", ") Format(", ") MarshalJSON(", ") MarshalText(", ") Clone("} {
			if strings.Contains(body, "(m *PlaceholderMap"+method) || strings.Contains(body, "(m PlaceholderMap"+method) {
				t.Errorf("%s: PlaceholderMap must not implement %s", rel, strings.TrimLeft(method, ") "))
			}
		}
	}
}

func TestNoLogCallInTheLLMProviderOrRuntimeCodeCanCarryAPrompt(t *testing.T) {
	t.Parallel()
	for _, dir := range []string{"services/agents", "services/agentruntime"} {
		if _, err := os.Stat(filepath.Join(repoRoot, dir)); err == nil {
			assertNoLogging(t, dir)
		}
	}
}
