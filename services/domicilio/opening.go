package domicilio

import (
	"context"
	"errors"
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

const claimMinutes = 5

// Opened describes the outcome of Open ("Abrir teor").
type Opened struct {
	Before  bool
	Applied Applied
}

// Open claims, calls API.Open (registering ciência), writes the immutable
// DomicilioOpening log, and runs Apply. Returns non-empty reason on portal/setup refusal.
func Open(ctx context.Context, api API, client *models.DomicilioClient, comm *models.DomicilioCommunication, user *models.User, rep *models.DomicilioRepresentative, confirmText string) (Opened, string, error) {
	cred, err := models.CredentialForClient(ctx, client.FirmID, client.ID)
	if err != nil {
		return Opened{}, "", err
	}
	if cred == nil {
		return Opened{}, "Cadastre as credenciais da API desta empresa antes de abrir comunicações.", nil
	}
	claimed, err := claimOpening(ctx, comm)
	if err != nil {
		return Opened{}, "", err
	}
	if !claimed {
		return Opened{}, "Esta comunicação já foi aberta ou está sendo aberta por outra pessoa.", nil
	}

	return executeOpen(ctx, api, client, cred, comm, user, rep, confirmText)
}

func executeOpen(ctx context.Context, api API, client *models.DomicilioClient, cred *models.DomicilioCredential, comm *models.DomicilioCommunication, user *models.User, rep *models.DomicilioRepresentative, confirmText string) (Opened, string, error) {
	auth := AuthFor(client, cred, rep)
	if reason, err := ensureTenantForOpen(ctx, api, cred, &auth, comm); err != nil || reason != "" {
		return Opened{}, reason, err
	}
	res, openErr := api.Open(ctx, &auth, comm.ProcessNumber(), comm.SourceID)

	return finishOpen(ctx, api, &auth, client, comm, user, rep, confirmText, res, openErr)
}

func ensureTenantForOpen(ctx context.Context, api API, cred *models.DomicilioCredential, auth *APIAuth, comm *models.DomicilioCommunication) (string, error) {
	reason, err := ensureTenant(ctx, api, cred, auth)
	if err != nil || reason != "" {
		_ = releaseOpening(ctx, comm.FirmID, comm.ID)
	}

	return reason, err
}

func finishOpen(ctx context.Context, api API, auth *APIAuth, client *models.DomicilioClient, comm *models.DomicilioCommunication, user *models.User, rep *models.DomicilioRepresentative, confirmText string, res OpenResult, openErr error) (Opened, string, error) {
	zoneName, courtNow, err := resolveOpeningZone(ctx, comm)
	if err != nil {
		return Opened{}, "", err
	}
	entry := buildNewOpening(client, comm, user.ID, rep.CPF.Value, confirmText, zoneName, courtNow)
	if openErr != nil {
		return handleFailedOpen(ctx, comm, user, entry, openErr)
	}
	if err := recordSuccessfulOpening(ctx, entry, res); err != nil {
		return Opened{}, "", err
	}

	return applyOpenedCommunication(ctx, api, auth, client, comm, user, zoneName, courtNow, res)
}

func handleFailedOpen(ctx context.Context, comm *models.DomicilioCommunication, user *models.User, entry models.NewDomicilioOpening, openErr error) (Opened, string, error) {
	var apiErr *APIError
	if errors.As(openErr, &apiErr) && apiErr.HTTPStatus != nil {
		s := int32(*apiErr.HTTPStatus)
		entry.HTTPStatus = &s
	}
	entry.Result = models.DomicilioOpeningFailed
	if _, err := models.RecordDomicilioOpening(ctx, entry); err != nil {
		return Opened{}, "", err
	}
	_ = releaseOpening(ctx, comm.FirmID, comm.ID)
	_ = logComm(ctx, comm, &user.ID, "domicilio.opening_failed", map[string]any{"http_status": entry.HTTPStatus})

	return Opened{}, errMessagePT(openErr), nil
}

func recordSuccessfulOpening(ctx context.Context, entry models.NewDomicilioOpening, res OpenResult) error {
	status := int32(200)
	entry.Result = models.DomicilioOpeningOpened
	if res.AlreadyOpened {
		status = 422
		entry.Result = models.DomicilioOpeningAlreadyOpened
	}
	entry.HTTPStatus = &status
	_, err := models.RecordDomicilioOpening(ctx, entry)

	return err
}

func applyOpenedCommunication(ctx context.Context, api API, auth *APIAuth, client *models.DomicilioClient, comm *models.DomicilioCommunication, user *models.User, zoneName string, nowUTC time.Time, res OpenResult) (Opened, string, error) {
	vals := openedUpdateValues(ctx, api, auth, comm, user.ID, zoneName, nowUTC, res)
	if err := model.Update(ctx, comm, vals); err != nil {
		return Opened{}, "", err
	}
	resultTag := models.DomicilioOpeningOpened
	if res.AlreadyOpened {
		resultTag = models.DomicilioOpeningAlreadyOpened
	}
	if err := logComm(ctx, comm, &user.ID, "domicilio.opened", map[string]any{"result": resultTag, "court_time_zone": zoneName}); err != nil {
		return Opened{}, "", err
	}
	applied, err := Apply(ctx, client, comm, &user.ID)

	return Opened{Before: res.AlreadyOpened, Applied: applied}, "", err
}

func openedUpdateValues(ctx context.Context, api API, auth *APIAuth, comm *models.DomicilioCommunication, userID int64, zoneName string, nowUTC time.Time, res OpenResult) db.Values {
	outcome := comm.Outcome
	if outcome == models.DomicilioOutcomeCitationNotConfirmed {
		outcome = models.DomicilioOutcomePending
	}
	portalCiencia := comm.PortalCienciaOn
	if res.AlreadyOpened {
		portalCiencia = cienciaTakenElsewhere(ctx, api, auth, comm, zoneName)
	}
	vals := db.Values{
		"opened_at": nowUTC, "opened_by_id": userID, "portal_status": models.DomicilioStatusAware,
		"portal_ciencia_on": portalCiencia, "outcome": outcome,
	}
	if res.Content != nil {
		enc := crypt.NewEncrypted(*res.Content)
		vals["content"] = &enc
	}

	return vals
}

func resolveOpeningZone(ctx context.Context, comm *models.DomicilioCommunication) (string, time.Time, error) {
	lc, err := LinkedCase(ctx, comm)
	if err != nil {
		return "", time.Time{}, err
	}
	court := CourtOf(comm, lc)
	zoneName, err := models.TimeZoneFor(ctx, court)
	if err != nil {
		return "", time.Time{}, err
	}

	return zoneName, date.Now(ctx), nil
}

func buildNewOpening(client *models.DomicilioClient, comm *models.DomicilioCommunication, userID int64, cpf, confirmText, zoneName string, nowUTC time.Time) models.NewDomicilioOpening {
	loc, err := time.LoadLocation(zoneName)
	if err != nil {
		loc = zone.Location
	}
	local := nowUTC.In(loc)

	return models.NewDomicilioOpening{
		Client: client, Communication: comm, UserID: userID, CPF: cpf,
		OpenedAt: nowUTC, CourtLocalAt: local.Format(time.RFC3339),
		CourtTimeZone: zoneName, CourtLocalDate: date.Of(local), ConfirmationText: confirmText,
	}
}

func claimOpening(ctx context.Context, comm *models.DomicilioCommunication) (bool, error) {
	now := date.Now(ctx)
	stale := now.Add(-claimMinutes * time.Minute)
	res, err := db.Exec(ctx,
		`UPDATE domicilio_communications SET opening_claimed_at = ?
		 WHERE id = ? AND firm_id = ? AND opened_at IS NULL
		 AND (opening_claimed_at IS NULL OR opening_claimed_at < ?)`,
		now, comm.ID, comm.FirmID, stale,
	)
	if err != nil {
		return false, err
	}
	affected, err := res.RowsAffected()

	return affected == 1, err
}

func releaseOpening(ctx context.Context, firmID, commID int64) error {
	_, err := db.Exec(ctx, "UPDATE domicilio_communications SET opening_claimed_at = NULL WHERE id = ? AND firm_id = ? AND opened_at IS NULL", commID, firmID)

	return err
}

func cienciaTakenElsewhere(ctx context.Context, api API, auth *APIAuth, comm *models.DomicilioCommunication, zoneName string) *date.Date {
	if comm.PortalCienciaOn != nil {
		return comm.PortalCienciaOn
	}
	items, err := api.List(ctx, auth, ListQuery{From: comm.SentOn, To: comm.SentOn.AddDays(6)})
	if err == nil {
		if aware := findAwareDate(items, comm.SourceID, zoneName); aware != nil {
			return aware
		}
	}
	fallback := comm.SentOn

	return &fallback
}

func findAwareDate(items []ListedCommunication, sourceID, zoneName string) *date.Date {
	for _, item := range items {
		if item.SourceID == sourceID && item.Aware != nil {
			d := item.Aware.DateIn(zoneName)
			return &d
		}
	}

	return nil
}

var _ = courtref.Ref{}
