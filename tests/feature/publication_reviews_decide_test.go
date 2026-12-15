package feature_test

import (
	"fmt"
	"slices"
	"testing"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

func TestKeepingLeavesTheDeadlineAsItWas(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	w.importItems(t, changedItem(t))
	rv := w.pending(t)

	wantSaved(t, w.decide(rv, map[string]any{"decision": "keep", "reason": "Retificação só corrigiu o nome da parte."}))

	got := w.reviewNow(t, rv.ID)
	if got.Status != "kept" || *got.DecidedByID != w.admin.User.ID || got.DecidedAt == nil {
		t.Fatalf("review = %+v", got)
	}
	if d := w.deadlineNow(t); d.FatalDeadline != w.deadline.FatalDeadline || *d.TriggerDate != *w.deadline.TriggerDate {
		t.Errorf("the deadline changed: %+v", d)
	}
	if !slices.Contains(actionsFor(t, w.a, "deadline", w.deadline.ID), "deadline.publication_review_kept") {
		t.Error("the decision must be logged")
	}
}

func TestRecalculatingRerunsTheEngineWithTheConfirmedTriggerDate(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	w.importItems(t, changedItem(t))
	rv := w.pending(t)
	fatal := w.previewedFatal(t, rv, "2026-12-02")
	if fatal == w.deadline.FatalDeadline.String() {
		t.Fatal("one more day of availability must move the fatal date")
	}

	wantSaved(t, w.decide(rv, map[string]any{"decision": "recalculate", "trigger_date": "2026-12-02", "confirmed_fatal_deadline": fatal}))

	wantRecalculated(t, w, rv, fatal)
}

func wantRecalculated(t *testing.T, w reviewWorld, rv models.PublicationReview, fatal string) {
	t.Helper()

	d := w.deadlineNow(t)
	wantDate(t, "fatal", d.FatalDeadline, fatal)
	wantDate(t, "trigger", *d.TriggerDate, "2026-12-02")
	wantDate(t, "availability", *d.AvailabilityDate, "2026-12-02")
	if *d.Length != *w.deadline.Length || *d.Unit != *w.deadline.Unit {
		t.Errorf("the rule must stay the same: %+v", d)
	}
	got := w.reviewNow(t, rv.ID)
	if got.Status != "recalculated" || got.FatalDeadlineAfter == nil || got.FatalDeadlineAfter.String() != fatal {
		t.Errorf("review = %+v", got)
	}
	if !slices.Contains(actionsFor(t, w.a, "deadline", w.deadline.ID), "deadline.publication_review_recalculated") {
		t.Error("the decision must be logged")
	}
}

func TestAFatalDateTheUserDidNotSeeIsRefused(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	w.importItems(t, changedItem(t))
	rv := w.pending(t)

	w.decide(rv, map[string]any{"decision": "recalculate", "trigger_date": "2026-12-02", "confirmed_fatal_deadline": "2027-03-01"}).AssertInvalid("trigger_date")
	w.decide(rv, map[string]any{"decision": "recalculate", "trigger_date": "2026-12-02"}).AssertInvalid("trigger_date")

	if w.reviewNow(t, rv.ID).Status != "pending" || w.deadlineNow(t).FatalDeadline != w.deadline.FatalDeadline {
		t.Error("nothing may change without a confirmed date")
	}
}

func TestCancellingRequiresAReasonAndClosesTheDeadline(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	w.importItems(t, cancelledItem(t))
	rv := w.pending(t)

	w.decide(rv, map[string]any{"decision": "cancel"}).AssertInvalidMessage("reason", "Informe o motivo do cancelamento do prazo.")
	wantSaved(t, w.decide(rv, map[string]any{"decision": "cancel", "reason": "Publicação cancelada pelo tribunal."}))

	d := w.deadlineNow(t)
	if d.CancelledAt == nil || *d.CancelledByID != w.admin.User.ID || *d.CancellationReason != "Publicação cancelada pelo tribunal." || d.CompletedAt != nil {
		t.Fatalf("deadline = %+v", d)
	}
	if w.reviewNow(t, rv.ID).Status != "cancelled" {
		t.Error("the review must be cancelled")
	}
	wantReasonNotLogged(t, w)
	wantGoneFromOpenList(t, w)
	wantClosedToWorkflow(t, w)
}

// wantReasonNotLogged: the free-text reason may describe a sealed case.
func wantReasonNotLogged(t *testing.T, w reviewWorld) {
	t.Helper()

	logs, err := model.Query[models.ActivityLog]().WhereEq("action", "deadline.cancelled").WhereEq("subject_id", w.deadline.ID).Get(w.a.Client.Context())
	if err != nil || len(logs) != 1 {
		t.Fatalf("logs = %d, %v", len(logs), err)
	}
	if _, has := logs[0].Metadata.V["reason"]; has {
		t.Errorf("the free-text reason must not be logged: %v", logs[0].Metadata.V)
	}
}

// wantGoneFromOpenList: a cancelled deadline is closed, so out of the open list.
func wantGoneFromOpenList(t *testing.T, w reviewWorld) {
	t.Helper()

	res := w.admin.Client().Get(deadlinesPath)
	if got := res.Prop[[]any]("deadlines"); len(got) != 0 {
		t.Errorf("%d open deadlines", len(got))
	}
	if got := res.Prop[[]any]("publication_reviews"); len(got) != 0 {
		t.Errorf("%d pending reviews", len(got))
	}
}

func wantClosedToWorkflow(t *testing.T, w reviewWorld) {
	t.Helper()

	w.admin.Client().Post(fmt.Sprintf("/erp/juridico/prazos/%d/inicio", w.deadline.ID), nil).
		AssertInvalidMessage("workflow", "Este prazo foi cancelado e não admite mais andamento.")
	show := w.admin.Client().Get(fmt.Sprintf("/erp/juridico/prazos/%d", w.deadline.ID)).AssertOK()
	if show.Prop[*string]("deadline.cancelled_on") == nil {
		t.Error("expected deadline.cancelled_on to be set")
	}
	for _, key := range []string{"abilities.assign", "abilities.start", "abilities.file", "abilities.check"} {
		if show.Prop[bool](key) {
			t.Errorf("expected %s to be false on cancelled deadline", key)
		}
	}
}

func TestADecidedReviewCannotBeDecidedAgain(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	w.importItems(t, cancelledItem(t))
	rv := w.pending(t)

	wantSaved(t, w.decide(rv, map[string]any{"decision": "keep"}))
	w.decide(rv, map[string]any{"decision": "cancel", "reason": "Mudei de ideia."}).AssertInvalidMessage("decision", "Esta revisão já foi decidida.")

	if w.reviewNow(t, rv.ID).Status != "kept" || w.deadlineNow(t).CancelledAt != nil {
		t.Fatal("a decided review must not change")
	}
	// A later change opens a fresh review: the decided one stays as history.
	w.importItems(t, originalItem(t))
	if all := w.reviewsOf(t); len(all) != 2 || all[1].Status != "pending" {
		t.Fatalf("reviews = %+v", all)
	}
}

func TestADeadlineClosedMeanwhileCanOnlyBeKept(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	w.importItems(t, cancelledItem(t))
	rv := w.pending(t)
	w.closeDeadline(t)

	w.decide(rv, map[string]any{"decision": "cancel", "reason": "Cancelada."}).AssertInvalid("decision")
	wantSaved(t, w.decide(rv, map[string]any{"decision": "keep"}))

	if w.reviewNow(t, rv.ID).Status != "kept" {
		t.Error("keeping must still work")
	}
}

func TestAPublicationDecisionSupersedesAPendingCalendarReview(t *testing.T) {
	t.Parallel()
	w := newReviewWorld(t)
	w.importItems(t, cancelledItem(t))
	rv := w.pending(t)
	calendarReview := models.DeadlineReview{
		FirmID: w.a.Model.ID, DeadlineID: w.deadline.ID, Status: models.ReviewPending, PreviousFatalDeadline: w.deadline.FatalDeadline,
		ProposedFatalDeadline: w.deadline.FatalDeadline, PreviousSoftDeadline: w.deadline.SoftDeadline, ProposedSoftDeadline: w.deadline.SoftDeadline,
		Reason: "Calendário forense", ProposedCalculation: *w.deadline.Calculation,
	}
	if err := model.Create(w.a.Client.Context(), &calendarReview); err != nil {
		t.Fatal(err)
	}
	wantSaved(t, w.decide(rv, map[string]any{"decision": "cancel", "reason": "Publicação cancelada."}))
	got, err := model.Query[models.DeadlineReview]().WhereEq("id", calendarReview.ID).First(w.a.Client.Context())
	if err != nil || got.Status != models.ReviewSuperseded {
		t.Fatalf("calendar review = %+v, %v", got, err)
	}
}
