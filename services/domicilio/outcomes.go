package domicilio

import (
	"context"
	"database/sql"
	"errors"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

const (
	// DefaultLengthBusinessDays is CPC Art. 218 §3º when the court sends no term.
	DefaultLengthBusinessDays = 5
	// SoftOffsetDays is the default internal offset before the fatal date.
	SoftOffsetDays = 2
)

// AppliedKind classifies Apply's outcome.
type AppliedKind string

const (
	AppliedUnchanged            AppliedKind = "unchanged"
	AppliedWaiting              AppliedKind = "waiting"
	AppliedCancelled            AppliedKind = "cancelled"
	AppliedDeadlineCreated      AppliedKind = "deadline_created"
	AppliedDeadlineUpdated      AppliedKind = "deadline_updated"
	AppliedCitationNotConfirmed AppliedKind = "citation_not_confirmed"
	AppliedNeedsCase            AppliedKind = "needs_case"
	AppliedDeadlineFailed       AppliedKind = "deadline_failed"
)

// Applied reports the result of evaluating one communication.
type Applied struct {
	Kind       AppliedKind
	DeadlineID *int64
}

// Apply evaluates one pending communication in its court's local today and applies it.
func Apply(ctx context.Context, client *models.DomicilioClient, comm *models.DomicilioCommunication, actorID *int64) (Applied, error) {
	if comm.Outcome != models.DomicilioOutcomePending {
		return Applied{Kind: AppliedUnchanged}, nil
	}
	facts, legalCase, court, cal, err := prepareEvaluation(ctx, client, comm)
	if err != nil {
		return Applied{}, err
	}

	return dispatchDecision(ctx, comm, legalCase, court, cal, Decide(facts, cal, court), actorID)
}

func prepareEvaluation(ctx context.Context, client *models.DomicilioClient, comm *models.DomicilioCommunication) (Facts, *models.LegalCase, courtref.Ref, *deadlines.CourtCalendar, error) {
	lc, err := LinkedCase(ctx, comm)
	if err != nil {
		return Facts{}, nil, courtref.Ref{}, nil, err
	}
	court := CourtOf(comm, lc)
	today, cal, aware, err := loadCalendarAndAware(ctx, comm, court)
	facts := Facts{
		CommunicationType: comm.CommunicationType, PublicLaw: client.IsPublicLaw(), PortalStatus: comm.PortalStatus,
		SentOn: comm.SentOn, CienciaDueOn: comm.CienciaDueOn, AwareOn: aware, Today: today,
	}

	return facts, lc, court, cal, err
}

func loadCalendarAndAware(ctx context.Context, comm *models.DomicilioCommunication, court courtref.Ref) (date.Date, *deadlines.CourtCalendar, *date.Date, error) {
	today, err := courtToday(ctx, court)
	if err != nil {
		return date.Date{}, nil, nil, err
	}
	cal, err := models.LoadCourtCalendar(ctx, comm.FirmID, court, comm.SentOn.AddDays(-7))
	if err != nil {
		return date.Date{}, nil, nil, err
	}
	aware, err := awareOn(ctx, comm)

	return today, cal, aware, err
}

func courtToday(ctx context.Context, court courtref.Ref) (date.Date, error) {
	zoneName, err := models.TimeZoneFor(ctx, court)
	if err != nil {
		return date.Date{}, err
	}
	loc, err := time.LoadLocation(zoneName)
	if err != nil {
		return date.Of(date.Now(ctx)), nil
	}

	return date.Of(date.Now(ctx).In(loc)), nil
}

func dispatchDecision(ctx context.Context, comm *models.DomicilioCommunication, lc *models.LegalCase, court courtref.Ref, _ *deadlines.CourtCalendar, dec Decision, actorID *int64) (Applied, error) {
	switch dec.Kind {
	case DecisionWait:
		return Applied{Kind: AppliedWaiting}, nil
	case DecisionCancelled:
		return applyCancelled(ctx, comm, actorID)
	case DecisionCitationNotConfirmed:
		return applyCitationNotConfirmed(ctx, comm, dec, actorID)
	case DecisionDeadline:
		if lc == nil {
			return applyNeedsCase(ctx, comm, dec, actorID)
		}

		return CreateDeadline(ctx, comm, lc, court, dec.Trigger, dec.Date, actorID)
	default:
		return Applied{Kind: AppliedUnchanged}, nil
	}
}

func applyCancelled(ctx context.Context, comm *models.DomicilioCommunication, actorID *int64) (Applied, error) {
	if err := model.Update(ctx, comm, db.Values{"outcome": models.DomicilioOutcomeCancelled}); err != nil {
		return Applied{}, err
	}
	err := logComm(ctx, comm, actorID, "domicilio.communication_cancelled", map[string]any{})

	return Applied{Kind: AppliedCancelled}, err
}

func applyCitationNotConfirmed(ctx context.Context, comm *models.DomicilioCommunication, dec Decision, actorID *int64) (Applied, error) {
	now := date.Now(ctx)
	vals := db.Values{
		"outcome":               models.DomicilioOutcomeCitationNotConfirmed,
		"alert_kind":            models.DomicilioAlertCitationNotConfirmed,
		"alert_raised_at":       &now,
		"suggested_task_due_on": &dec.TaskDueOn,
	}
	if err := model.Update(ctx, comm, vals); err != nil {
		return Applied{}, err
	}
	err := logComm(ctx, comm, actorID, "domicilio.citation_not_confirmed", map[string]any{
		"alert_on": dec.AlertOn, "suggested_task_due_on": dec.TaskDueOn,
	})

	return Applied{Kind: AppliedCitationNotConfirmed}, err
}

func applyNeedsCase(ctx context.Context, comm *models.DomicilioCommunication, dec Decision, actorID *int64) (Applied, error) {
	if comm.AlertKind == nil || *comm.AlertKind != models.DomicilioAlertNeedsCase {
		now := date.Now(ctx)
		if err := model.Update(ctx, comm, db.Values{"alert_kind": models.DomicilioAlertNeedsCase, "alert_raised_at": &now}); err != nil {
			return Applied{}, err
		}
		if err := logComm(ctx, comm, actorID, "domicilio.needs_case", map[string]any{"trigger": dec.Trigger, "date": dec.Date}); err != nil {
			return Applied{}, err
		}
	}

	return Applied{Kind: AppliedNeedsCase}, nil
}

// CreateDeadline creates a procedural deadline or adds the portal trigger to an
// existing paired DJEN deadline (#103 F3).
func CreateDeadline(ctx context.Context, comm *models.DomicilioCommunication, lc *models.LegalCase, court courtref.Ref, trigger deadlines.TriggerKind, trigDate date.Date, actorID *int64) (Applied, error) {
	portal := deadlines.AlternateTrigger{Kind: trigger, Date: trigDate}
	pub, err := pairedPublication(ctx, comm, lc)
	if err != nil {
		return Applied{}, err
	}
	if id, updated, err := tryUpdatePaired(ctx, comm, pub, portal, actorID); err != nil || updated {
		return Applied{Kind: AppliedDeadlineUpdated, DeadlineID: &id}, err
	}
	req, title, prov := buildDeadlineRequest(comm, lc, pub, court, portal)

	return persistNewDeadline(ctx, comm, lc, req, title, prov, pub, trigger, actorID)
}

func tryUpdatePaired(ctx context.Context, comm *models.DomicilioCommunication, pub *models.Publication, portal deadlines.AlternateTrigger, actorID *int64) (int64, bool, error) {
	if pub == nil {
		return 0, false, nil
	}
	existing, err := openDeadlineOf(ctx, pub)
	if err != nil || existing == nil {
		return 0, false, err
	}
	ok, err := deadlinecalc.AddAlternateTrigger(ctx, existing, portal, actorID)
	if err != nil || !ok {
		return 0, false, err
	}
	if err := markDeadlineOutcome(ctx, comm, existing.ID); err != nil {
		return 0, false, err
	}
	err = logComm(ctx, comm, actorID, "domicilio.deadline_updated", map[string]any{"deadline_id": existing.ID})

	return existing.ID, true, err
}

func buildDeadlineRequest(comm *models.DomicilioCommunication, _ *models.LegalCase, pub *models.Publication, court courtref.Ref, portal deadlines.AlternateTrigger) (deadlines.Request, string, bool) {
	length, prov := lengthOf(comm)
	tk, td := portal.Kind, portal.Date
	var alt *deadlines.AlternateTrigger
	if pub != nil {
		tk, td, alt = deadlines.Availability, pub.AvailabilityDate, &portal
	}
	req := deadlines.Request{
		Kind: deadlines.Procedural, TriggerKind: tk, TriggerDate: td, Length: length,
		Unit: deadlines.BusinessDays, Court: court, SoftOffsetDays: SoftOffsetDays, Alternate: alt,
	}

	return req, titleOf(comm, prov), prov
}

func persistNewDeadline(ctx context.Context, comm *models.DomicilioCommunication, lc *models.LegalCase, req deadlines.Request, title string, prov bool, pub *models.Publication, trigger deadlines.TriggerKind, actorID *int64) (Applied, error) {
	cal, err := deadlinecalc.CalendarFor(ctx, lc.FirmID, req)
	if err != nil {
		return Applied{}, err
	}
	if _, calcErr := cal.Calculate(req); calcErr != nil {
		return recordDeadlineFailed(ctx, comm, trigger, actorID)
	}
	dl, err := deadlinecalc.Create(ctx, lc, actorID, deadlinecalc.New{Title: title, AssigneeID: lc.ResponsibleUserID, Request: req})
	if err != nil {
		return Applied{}, err
	}
	if err := linkPubDeadline(ctx, pub, dl.ID, actorID); err != nil {
		return Applied{}, err
	}

	return finishCreatedDeadline(ctx, comm, dl.ID, trigger, prov, actorID)
}

func finishCreatedDeadline(ctx context.Context, comm *models.DomicilioCommunication, id int64, trigger deadlines.TriggerKind, prov bool, actorID *int64) (Applied, error) {
	if err := markDeadlineOutcome(ctx, comm, id); err != nil {
		return Applied{}, err
	}
	err := logComm(ctx, comm, actorID, "domicilio.deadline_created", map[string]any{
		"deadline_id": id, "trigger": trigger, "provisional_length": prov,
	})

	return Applied{Kind: AppliedDeadlineCreated, DeadlineID: &id}, err
}

func linkPubDeadline(ctx context.Context, pub *models.Publication, deadlineID int64, actorID *int64) error {
	if pub == nil {
		return nil
	}
	row := models.PublicationDeadline{FirmID: pub.FirmID, PublicationID: pub.ID, DeadlineID: deadlineID, CreatedByID: actorID}

	return model.Create(ctx, &row)
}

func recordDeadlineFailed(ctx context.Context, comm *models.DomicilioCommunication, trigger deadlines.TriggerKind, actorID *int64) (Applied, error) {
	now := date.Now(ctx)
	if err := model.Update(ctx, comm, db.Values{
		"outcome": models.DomicilioOutcomeDeadlineFailed, "alert_kind": models.DomicilioAlertDeadlineFailed, "alert_raised_at": &now,
	}); err != nil {
		return Applied{}, err
	}
	err := logComm(ctx, comm, actorID, "domicilio.deadline_failed", map[string]any{"trigger": trigger})

	return Applied{Kind: AppliedDeadlineFailed}, err
}

func markDeadlineOutcome(ctx context.Context, comm *models.DomicilioCommunication, id int64) error {
	var alert *string
	if comm.AlertKind != nil && *comm.AlertKind == models.DomicilioAlertCitationNotConfirmed {
		v := models.DomicilioAlertCitationNotConfirmed
		alert = &v
	}

	return model.Update(ctx, comm, db.Values{
		"outcome": models.DomicilioOutcomeDeadline, "deadline_id": id, "alert_kind": alert,
	})
}

// CourtOf resolves the court reference from the communication or its linked case.
func CourtOf(comm *models.DomicilioCommunication, lc *models.LegalCase) courtref.Ref {
	if comm.CourtRef != nil {
		if ref, ok := courtref.Parse(*comm.CourtRef); ok {
			return ref
		}
	}
	if lc != nil {
		return deadlinecalc.CourtFor(nil, lc)
	}

	return courtref.Ref{}
}

// LinkedCase loads the linked LegalCase if present and firm-owned.
func LinkedCase(ctx context.Context, comm *models.DomicilioCommunication) (*models.LegalCase, error) {
	if comm.LegalCaseID == nil {
		return nil, nil
	}
	found, err := model.Query[models.LegalCase]().WhereEq("id", *comm.LegalCaseID).WhereEq("firm_id", comm.FirmID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	return &found, err
}

func awareOn(ctx context.Context, comm *models.DomicilioCommunication) (*date.Date, error) {
	opening, err := firstOpeningDate(ctx, comm)
	if err != nil {
		return nil, err
	}
	portal := portalAwareDate(comm)
	if opening != nil && portal != nil && portal.Before(*opening) {
		return portal, nil
	}
	if opening != nil {
		return opening, nil
	}

	return portal, nil
}

func firstOpeningDate(ctx context.Context, comm *models.DomicilioCommunication) (*date.Date, error) {
	row, err := model.Query[models.DomicilioOpening]().WhereEq("firm_id", comm.FirmID).
		WhereEq("domicilio_communication_id", comm.ID).
		WhereIn("result", []string{models.DomicilioOpeningOpened, models.DomicilioOpeningAlreadyOpened}).
		OrderBy("id").First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	d := row.CourtLocalDate

	return &d, nil
}

func portalAwareDate(comm *models.DomicilioCommunication) *date.Date {
	if comm.PortalStatus != models.DomicilioStatusAware && comm.PortalStatus != models.DomicilioStatusContentObtained {
		return nil
	}

	return comm.PortalCienciaOn
}

func lengthOf(comm *models.DomicilioCommunication) (int, bool) {
	if comm.TermUnit != nil && *comm.TermUnit == "DIAS" && comm.TermLength != nil && *comm.TermLength > 0 {
		return int(*comm.TermLength), false
	}

	return DefaultLengthBusinessDays, true
}

func titleOf(comm *models.DomicilioCommunication, provisional bool) string {
	act := "Prazo da intimação"
	if comm.CommunicationType == models.DomicilioTypeCitation {
		act = "Resposta à citação"
	}
	if provisional {
		return act + " (Domicílio Judicial Eletrônico) — prazo provisório de 5 dias, conferir o teor"
	}

	return act + " (Domicílio Judicial Eletrônico)"
}

func pairedPublication(ctx context.Context, comm *models.DomicilioCommunication, lc *models.LegalCase) (*models.Publication, error) {
	if comm.DJENPublicationID != nil {
		return findPairedExplicit(ctx, comm, lc)
	}
	candidates, err := model.Query[models.Publication]().WhereEq("firm_id", comm.FirmID).
		WhereEq("legal_case_id", lc.ID).WhereRaw("source <> 'stf_manual'").
		WhereEq("availability_date", comm.SentOn).WhereNull("cancelled_on").WhereEq("source_active", true).
		Limit(2).Get(ctx)
	if err != nil || len(candidates) != 1 {
		return nil, err
	}

	return &candidates[0], nil
}

func findPairedExplicit(ctx context.Context, comm *models.DomicilioCommunication, lc *models.LegalCase) (*models.Publication, error) {
	found, err := model.Query[models.Publication]().WhereEq("id", *comm.DJENPublicationID).
		WhereEq("firm_id", comm.FirmID).WhereEq("legal_case_id", lc.ID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	return &found, err
}

func openDeadlineOf(ctx context.Context, pub *models.Publication) (*models.Deadline, error) {
	links, err := model.Query[models.PublicationDeadline]().WhereEq("firm_id", pub.FirmID).
		WhereEq("publication_id", pub.ID).Get(ctx)
	if err != nil || len(links) == 0 {
		return nil, err
	}
	ids := make([]int64, len(links))
	for i := range links {
		ids[i] = links[i].DeadlineID
	}
	found, err := model.Query[models.Deadline]().WhereIn("id", ids).WhereEq("firm_id", pub.FirmID).
		WhereNull("completed_at").WhereNull("cancelled_at").OrderBy("id").First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	return &found, err
}

func logComm(ctx context.Context, comm *models.DomicilioCommunication, actorID *int64, action string, meta map[string]any) error {
	meta["domicilio_client_id"] = comm.DomicilioClientID
	meta["legal_case_id"] = comm.LegalCaseID
	meta["communication_type"] = comm.CommunicationType
	id := comm.ID
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &comm.FirmID, UserID: actorID, Action: action,
		SubjectType: models.DomicilioSubjectCommunication, SubjectID: &id, Metadata: meta,
	})

	return err
}

// Note legalcase unused import prevention if needed; keep clean.
var _ = legalcase.SurfaceDomicilioCommunication
