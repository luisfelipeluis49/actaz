package feature_test

import (
	"slices"
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
)

func TestACancelledPublicationFlagsItsOpenDeadlineWithoutTouchingIt(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)

	w.importItems(t, cancelledItem(t))

	rv := w.pending(t)
	if rv.Kind != models.ReviewKindCancelled || rv.Status != "pending" || rv.PreviousSHA256 != w.pub.ContentSHA256 {
		t.Fatalf("review = %+v", rv)
	}
	if rv.CurrentSHA256 != storedPub(t, w.a, "900000001").ContentSHA256 || rv.PreviousSHA256 == rv.CurrentSHA256 || rv.FatalDeadlineBefore != w.deadline.FatalDeadline {
		t.Errorf("hashes/fatal wrong: %+v", rv)
	}
	if got := w.deadlineNow(t); got.FatalDeadline != w.deadline.FatalDeadline || got.CancelledAt != nil {
		t.Errorf("the deadline must never change silently: %+v", got)
	}
	if got := actionsFor(t, w.a, "deadline", w.deadline.ID); !slices.Contains(got, "deadline.publication_review_opened") {
		t.Errorf("actions = %v", got)
	}
}

func TestChangedContentFlagsTheDeadlineAsChanged(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)

	w.importItems(t, changedItem(t))

	if got := w.pending(t).Kind; got != models.ReviewKindChanged {
		t.Fatalf("kind = %s", got)
	}
}

func TestReimportingWhilePendingDoesNotDuplicateAndACancellationWins(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)

	for _, item := range []map[string]any{changedItem(t), changedItem(t), cancelledItem(t), cancelledItem(t)} {
		w.importItems(t, item)
	}

	rv := w.pending(t)
	if rv.Kind != models.ReviewKindCancelled || rv.PreviousSHA256 != w.pub.ContentSHA256 {
		t.Fatalf("review = %+v, want a cancellation keeping the original hash", rv)
	}
	if rv.CurrentSHA256 != storedPub(t, w.a, "900000001").ContentSHA256 {
		t.Error("the review must follow the latest hash")
	}
}

func TestClosedDeadlinesAreNotFlagged(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	w.closeDeadline(t)

	w.importItems(t, cancelledItem(t))

	if got := w.reviewsOf(t); len(got) != 0 {
		t.Fatalf("%d reviews for a closed deadline", len(got))
	}
}
