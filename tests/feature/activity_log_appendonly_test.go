package feature_test

import (
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"testing"
)

// The migrated schema has NO trigger on activity_log (docs/migration/contract/schema.sql; the Rust app relies on the
// code alone, and ADR 0019 deletes `court_credential.revealed` rows after five years). So append-only is enforced here:
// no Go file may update or delete activity_log rows, and models.ActivityLog has no update or delete function.
// The retention job (ADR 0019) is the one planned exception and must be added to the allow-list below with its test.
var (
	mutatesLog = regexp.MustCompile("(?is)(update\\s+\"?activity_log\\b|delete\\s+from\\s+\"?activity_log\\b|truncate\\s+(table\\s+)?\"?activity_log\\b)")
	modelWrite = regexp.MustCompile(`model\.(Update|Delete|ForceDelete|Upsert|UpdateOrCreate)\w*[^\n]*ActivityLog`)
	allowed    = map[string]string{}
)

func TestNoGoCodeUpdatesOrDeletesActivityLogRows(t *testing.T) {
	root := filepath.Join("..", "..")
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil || !isProductionGo(d) {
			return skipOr(d, err)
		}
		src, readErr := os.ReadFile(path)
		rel, _ := filepath.Rel(root, path)
		if _, ok := allowed[rel]; !ok && readErr == nil && (mutatesLog.Match(src) || modelWrite.Match(src)) {
			t.Errorf("%s modifies activity_log rows; the log is append-only", rel)
		}

		return readErr
	})
	if err != nil {
		t.Fatal(err)
	}
}

func isProductionGo(d fs.DirEntry) bool {
	return !d.IsDir() && strings.HasSuffix(d.Name(), ".go") && !strings.HasSuffix(d.Name(), "_test.go")
}

// skipOr skips vendored and Rust directories, and passes a walk error through.
func skipOr(d fs.DirEntry, err error) error {
	if err != nil {
		return err
	}
	if d.IsDir() && slices.Contains([]string{"node_modules", ".git", "src", "target"}, d.Name()) {
		return filepath.SkipDir
	}

	return nil
}

func TestTheAppendOnlyScannerCatchesWhatItShould(t *testing.T) {
	for _, bad := range []string{
		`db.Exec(ctx, "update activity_log set action = 'x'")`,
		`db.Exec(ctx, "DELETE FROM activity_log where id = 1")`,
		`db.Exec(ctx, "truncate table activity_log")`,
		`model.Update(ctx, &models.ActivityLog{}, vals)`,
		`model.Delete[models.ActivityLog](ctx, row)`,
	} {
		if !mutatesLog.MatchString(bad) && !modelWrite.MatchString(bad) {
			t.Errorf("not caught: %s", bad)
		}
	}
	if mutatesLog.MatchString(`select * from activity_log where id = 1`) {
		t.Error("a read must pass")
	}
}
