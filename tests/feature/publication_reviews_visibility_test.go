package feature_test

import (
	"encoding/json"
	"fmt"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestPendingReviewsShowOnPrazosTheCasePageAndTheAgenda(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	w.importItems(t, cancelledItem(t))
	rv := w.pending(t)

	w.admin.Client().Get(deadlinesPath).AssertInertia("Erp/Law/Deadlines/Index").
		AssertProp("publication_reviews.0.id", float64(rv.ID)).AssertProp("publication_reviews.0.deadline_id", float64(w.deadline.ID)).
		AssertProp("publication_reviews.0.kind", "cancelled").AssertProp("publication_reviews.0.case_label", pubCaseNumber).
		AssertPropMissing("publication_reviews.1")
	w.admin.Client().Get(dossierPath(w.kase.ID)).AssertProp("deadlines.0.publication_review_id", float64(rv.ID))
	fatal := w.deadline.FatalDeadline.String()
	items := w.admin.Client().Get(fmt.Sprintf("/erp/juridico/agenda?view=list&from=%s&to=%s", fatal, fatal)).Prop[[]map[string]any]("items")
	agendaWantReview(t, items, w.deadline.ID, rv.ID)
	w.admin.Client().Get(reviewPath(rv)).AssertInertia("Erp/Law/PublicationReviews/Show").
		AssertProp("review.status", "pending").AssertProp("deadline.id", float64(w.deadline.ID)).
		AssertProp("legal_case.case_number", pubCaseNumber).AssertProp("can_decide", true)
}

func TestViewersSeeReviewsButOnlyCaseManagersDecide(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	w.importItems(t, cancelledItem(t))
	rv := w.pending(t)
	viewer := w.a.Staff().Client()

	viewer.Get(reviewPath(rv)).AssertInertia("Erp/Law/PublicationReviews/Show").AssertProp("can_decide", false)
	tests.AssertForbidden(t, tests.JSON(viewer).PostJSON(reviewPath(rv)+"/decisao", map[string]any{"decision": "keep"}))
	tests.AssertForbidden(t, tests.JSON(viewer).Get(reviewPath(rv)+"/calculo?trigger_date=2026-12-02"))
	if w.reviewNow(t, rv.ID).Status != "pending" {
		t.Fatal("a viewer must not change the review")
	}
}

func TestOtherFirmsNeverSeeOrDecideAReview(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	w.importItems(t, cancelledItem(t))
	rv := w.pending(t)
	other := tests.JSON(w.b.Admin().Client())
	missing := fmt.Sprintf("/erp/juridico/prazos/revisoes-publicacao/%d", rv.ID+999999)

	tests.AssertNotFound(t, other.Get(reviewPath(rv)), other.Get(missing))
	tests.AssertNotFound(t, other.Get(reviewPath(rv)+"/calculo?trigger_date=2026-12-02"), other.Get(missing+"/calculo?trigger_date=2026-12-02"))
	cancel := map[string]any{"decision": "cancel", "reason": "x"}
	tests.AssertNotFound(t, other.PostJSON(reviewPath(rv)+"/decisao", cancel), other.PostJSON(missing+"/decisao", cancel))
	if got := w.b.Admin().Client().Get(deadlinesPath).Prop[[]any]("publication_reviews"); len(got) != 0 {
		t.Fatalf("%d foreign reviews", len(got))
	}
	if w.reviewNow(t, rv.ID).Status != "pending" || w.deadlineNow(t).CancelledAt != nil {
		t.Fatal("another firm changed the review")
	}
}

func TestASealedCaseReviewIsFlaggedButHiddenFromNonMembers(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	if err := legalcase.Seal(w.a.Client.Context(), &w.kase, w.admin.User.ID); err != nil {
		t.Fatal(err)
	}
	w.importItems(t, cancelledItem(t))
	rv := w.pending(t)
	outsider := w.a.Lawyer().Client()

	tests.JSON(outsider).Get(reviewPath(rv)).AssertNotFound()
	tests.JSON(outsider).PostJSON(reviewPath(rv)+"/decisao", map[string]any{"decision": "keep"}).AssertNotFound()
	if got := outsider.Get(deadlinesPath).Prop[[]any]("publication_reviews"); len(got) != 0 {
		t.Fatalf("%d reviews visible to non-member", len(got))
	}
	w.admin.Client().Get(deadlinesPath).AssertProp("publication_reviews.0.case_label", pubCaseNumber)
	wantNoCNJInDeadlineLogs(t, w)
}

func wantNoCNJInDeadlineLogs(t *testing.T, w reviewWorld) {
	t.Helper()

	logs, err := model.Query[models.ActivityLog]().WhereEq("subject_type", "deadline").WhereEq("subject_id", w.deadline.ID).Get(w.a.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	for _, entry := range logs {
		raw, _ := json.Marshal(entry.Metadata.V)
		if strings.Contains(string(raw), "1000123") {
			t.Fatalf("sealed CNJ leaked into activity log: %s", raw)
		}
	}
}

func TestTheDashboardCountsTheAssigneesPendingReviews(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	w.importItems(t, cancelledItem(t))
	rv := w.pending(t)

	w.admin.Client().Get("/erp").AssertInertia("Erp/Dashboard").
		AssertProp("publication_ops.my_pending_reviews", float64(1)).
		AssertProp("publication_ops.my_reviews.0.id", float64(rv.ID))
	w.a.Staff().Client().Get("/erp").AssertProp("publication_ops.my_pending_reviews", float64(0))
	w.b.Admin().Client().Get("/erp").AssertProp("publication_ops.my_pending_reviews", float64(0))
}

func TestACorrectedCommunicationKeepsTheOriginalDateAndOffersTheCorrectedOne(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	original := w.deadline.FatalDeadline
	w.importItems(t, changedItem(t))
	rv := w.pending(t)
	offered := w.previewedFatal(t, rv, "2026-12-02")

	w.admin.Client().Get(reviewPath(rv)).AssertInertia("Erp/Law/PublicationReviews/Show").
		AssertProp("deadline.fatal_deadline", original.String()).
		AssertProp("correction.trigger_date", "2026-12-02").
		AssertProp("correction.from_new_availability", true).
		AssertProp("correction.fatal_deadline", offered).
		AssertProp("suggested_trigger_date", "2026-12-02")
	if w.deadlineNow(t).FatalDeadline != original || offered <= original.String() {
		t.Fatalf("original=%s offered=%s", original, offered)
	}
}

func TestACancelledCommunicationOffersNoCorrectedDateAndChangesNothing(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	w.importItems(t, cancelledItem(t))
	rv := w.pending(t)

	w.admin.Client().Get(reviewPath(rv)).AssertInertia("Erp/Law/PublicationReviews/Show").
		AssertProp("review.kind", models.ReviewKindCancelled).
		AssertProp("correction", nil)
	if w.deadlineNow(t).FatalDeadline != w.deadline.FatalDeadline {
		t.Fatal("the deadline changed")
	}
}

func TestOnlyAvailabilityTriggeredDeadlinesGetACorrectedDate(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	if err := model.Update(w.a.Client.Context(), &w.deadline, db.Values{"trigger_kind": deadlines.Manual}); err != nil {
		t.Fatal(err)
	}
	w.importItems(t, changedItem(t))
	rv := w.pending(t)

	w.admin.Client().Get(reviewPath(rv)).AssertInertia("Erp/Law/PublicationReviews/Show").
		AssertProp("review.kind", models.ReviewKindChanged).
		AssertProp("correction", nil)
}
