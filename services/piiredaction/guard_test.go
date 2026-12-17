package piiredaction_test

import (
	"os"
	"path/filepath"
	"sort"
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

const (
	factoryFile = "services/piiredaction/factory.go"
	geminiFile  = "services/agents/gemini.go"
)

// repoSources lists the non-test Go files of the whole module (vendor-free).
func repoSources(t *testing.T) map[string]string {
	t.Helper()
	all := map[string]string{}
	for _, dir := range []string{"services", "support", "handlers", "jobs", "commands", "listeners", "bootstrap", "routes", "policies", "models", "http", "config"} {
		for rel, body := range goSources(t, dir) {
			all[rel] = body
		}
	}

	return all
}

func filesContaining(t *testing.T, needle string) []string {
	t.Helper()
	found := []string{}
	for rel, body := range repoSources(t) {
		if strings.Contains(body, needle) {
			found = append(found, rel)
		}
	}
	sort.Strings(found)

	return found
}

func TestGeminiProviderIsBuiltOnlyInTheRedactingFactory(t *testing.T) {
	t.Parallel()
	for _, rel := range filesContaining(t, "NewGeminiProvider(") {
		if rel != factoryFile && rel != geminiFile {
			t.Errorf("%s builds a Gemini provider outside the redacting factory", rel)
		}
	}
	if got := filesContaining(t, "agents.NewGeminiProvider("); len(got) != 1 || got[0] != factoryFile {
		t.Errorf("only %s may construct the provider, found %v", factoryFile, got)
	}
	for _, rel := range filesContaining(t, "GeminiProvider") {
		if !strings.HasPrefix(rel, "services/agents/gemini") && rel != factoryFile {
			t.Errorf("%s names GeminiProvider", rel)
		}
	}
}

func TestTheGeminiEndpointAppearsOnlyInGeminiGo(t *testing.T) {
	t.Parallel()
	if got := filesContaining(t, "generativelanguage.googleapis.com"); len(got) != 1 || got[0] != geminiFile {
		t.Fatalf("the Gemini host must live in %s only, found %v", geminiFile, got)
	}
}

func TestTheFactoryReturnsWrappedProvidersOnly(t *testing.T) {
	t.Parallel()
	body := goSources(t, "services/piiredaction")[factoryFile]
	if !strings.Contains(body, "return Wrap(agents.NewGeminiProvider(") {
		t.Error("the factory must wrap every Gemini provider it builds")
	}
	if strings.Contains(body, ") *agents.GeminiProvider") || strings.Contains(body, ") (*agents.GeminiProvider") {
		t.Error("the factory must not return a bare GeminiProvider")
	}
}

func TestTheAgentsDirectoryKeepsOnlyTheProviderFiles(t *testing.T) {
	t.Parallel()
	allowed := map[string]bool{
		"services/agents/agents.go": true, "services/agents/gemini.go": true, "services/agents/gemini_body.go": true,
		"services/agents/gemini_errors.go": true, "services/agents/gemini_input.go": true, "services/agents/gemini_output.go": true,
		"services/agents/gemini_parts.go": true, "services/agents/gemini_transport.go": true,
	}
	for rel := range goSources(t, "services/agents") {
		if !allowed[rel] {
			t.Errorf("%s is not part of the provider abstraction: another provider must not appear unnoticed", rel)
		}
	}
}
