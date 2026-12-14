package vault

import "testing"

func TestALinkedDocumentIsSkippedWhenCaseRecheckDeniesVisibility(t *testing.T) {
	t.Parallel()

	caseID := int64(42)
	if documentRowIsVisible(&caseID, nil) {
		t.Fatal("linked document must be skipped when visibleCase is nil")
	}
	if !documentRowIsVisible(nil, nil) {
		t.Fatal("unlinked document must remain visible when visibleCase is nil")
	}
}
