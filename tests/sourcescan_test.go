package tests

import (
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// TestNoTestBuildsTheApplicationAroundTheHarness keeps every test on tests.New:
// the framework's laraveltest.New skips the network guard, the committed
// reference data and the DATABASE_URL check. Only tests/ may call it.
func TestNoTestBuildsTheApplicationAroundTheHarness(t *testing.T) {
	root := ".."
	banned := "laraveltest" + ".New("

	err := filepath.WalkDir(root, func(path string, entry fs.DirEntry, err error) error {
		if err != nil || entry.IsDir() {
			return skipDir(path, err)
		}

		if outsideTests(root, path) && callsFramework(path, banned) {
			t.Errorf("%s calls the framework's test constructor; use tests.New (docs/migration/go-testing.md)", path)
		}

		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
}

func outsideTests(root, path string) bool {
	return strings.HasSuffix(path, ".go") && !strings.HasPrefix(path, filepath.Join(root, "tests")+string(filepath.Separator))
}

func callsFramework(path, call string) bool {
	body, err := os.ReadFile(path)

	return err == nil && strings.Contains(string(body), call)
}

func skipDir(path string, err error) error {
	if err != nil {
		return err
	}

	switch filepath.Base(path) {
	case "node_modules", ".git", "target", "vendor":
		return fs.SkipDir
	}

	return nil
}
