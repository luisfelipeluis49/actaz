package domicilio

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/cnj"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/domicilioapi"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/sealed"
)

const (
	// OverlapDays re-lists days before watermark to catch status updates during 10-day ciência.
	OverlapDays = 14
	// MaxLookbackDays bounds the first run or runs after a long pause.
	MaxLookbackDays = 60
)

// SyncSummary tracks metrics from SyncAll / SyncClient.
type SyncSummary struct {
	Clients       uint32
	FailedClients uint32
	Listed        uint32
	New           uint32
	Deadlines     uint32
	Alerts        uint32
}

// SyncAll lists every ready client company across firms and evaluates J4/J5.
func SyncAll(ctx context.Context, api API, today date.Date) (SyncSummary, error) {
	clients, err := model.Query[models.DomicilioClient]().WhereEq("monitoring_enabled", true).
		WhereNull("contract_ended_on").OrderBy("id").Get(ctx)
	if err != nil {
		return SyncSummary{}, err
	}
	var summary SyncSummary
	for i := range clients {
		if !clients[i].ChecklistComplete() {
			continue
		}
		summary.Clients++
		if err := syncOneChecked(ctx, api, &clients[i], today, &summary); err != nil {
			return summary, err
		}
	}

	return summary, nil
}

func syncOneChecked(ctx context.Context, api API, client *models.DomicilioClient, today date.Date, summary *SyncSummary) error {
	reason, err := SyncClient(ctx, api, client, today, summary)
	if err != nil {
		return err
	}
	if reason == "" {
		return nil
	}
	summary.FailedClients++

	return model.Update(ctx, client, db.Values{"last_list_error": truncateRunes(reason, 120)})
}

// SyncClient lists one company and applies pending outcomes. Returns non-empty
// failure reason for user-visible portal/setup errors; error is DB failure only.
func SyncClient(ctx context.Context, api API, client *models.DomicilioClient, today date.Date, summary *SyncSummary) (string, error) {
	cred, auth, reason, err := loadClientAuth(ctx, api, client)
	if err != nil || reason != "" {
		return reason, err
	}
	if reason, err := listAllWindows(ctx, api, client, auth, today, summary); err != nil || reason != "" {
		return reason, err
	}
	if err := markClientListed(ctx, client, today); err != nil {
		return "", err
	}
	if err := evaluatePendingForClient(ctx, client, summary); err != nil {
		return "", err
	}
	_ = cred

	return "", logClientListed(ctx, client, today)
}

func loadClientAuth(ctx context.Context, api API, client *models.DomicilioClient) (*models.DomicilioCredential, APIAuth, string, error) {
	rep, err := RepresentativeForListing(ctx, client)
	if err != nil {
		return nil, APIAuth{}, "", err
	}
	if rep == nil {
		return nil, APIAuth{}, "Nenhum representante ativo cadastrado.", nil
	}
	cred, err := models.CredentialForClient(ctx, client.FirmID, client.ID)
	if err != nil {
		return nil, APIAuth{}, "", err
	}
	if cred == nil {
		return nil, APIAuth{}, "Credenciais da API não cadastradas.", nil
	}
	auth := AuthFor(client, cred, rep)
	reason, err := ensureTenant(ctx, api, cred, &auth)

	return cred, auth, reason, err
}

func ensureTenant(ctx context.Context, api API, cred *models.DomicilioCredential, auth *APIAuth) (string, error) {
	if auth.TenantID != nil {
		return "", nil
	}
	tenant, err := api.Whoami(ctx, auth)
	if err != nil {
		return errMessagePT(err), nil
	}
	if err := model.Update(ctx, cred, db.Values{"tenant_id": tenant}); err != nil {
		return "", err
	}
	auth.TenantID = &tenant

	return "", nil
}

func listAllWindows(ctx context.Context, api API, client *models.DomicilioClient, auth APIAuth, today date.Date, summary *SyncSummary) (string, error) {
	for _, q := range Windows(client.ListedThrough, today) {
		items, err := api.List(ctx, &auth, q)
		if err != nil {
			return errMessagePT(err), nil
		}
		if err := storeWindowItems(ctx, client, items, summary); err != nil {
			return "", err
		}
	}

	return "", nil
}

func storeWindowItems(ctx context.Context, client *models.DomicilioClient, items []ListedCommunication, summary *SyncSummary) error {
	for _, item := range items {
		summary.Listed++
		isNew, err := storeListed(ctx, client, item)
		if err != nil {
			return err
		}
		if isNew {
			summary.New++
		}
	}

	return nil
}

func markClientListed(ctx context.Context, client *models.DomicilioClient, today date.Date) error {
	now := date.Now(ctx)

	return model.Update(ctx, client, db.Values{
		"listed_through": today, "last_listed_at": now, "last_list_error": nil,
	})
}

func evaluatePendingForClient(ctx context.Context, client *models.DomicilioClient, summary *SyncSummary) error {
	pending, err := model.Query[models.DomicilioCommunication]().WhereEq("firm_id", client.FirmID).
		WhereEq("domicilio_client_id", client.ID).WhereEq("outcome", models.DomicilioOutcomePending).OrderBy("id").Get(ctx)
	if err != nil {
		return err
	}
	for i := range pending {
		applied, err := Apply(ctx, client, &pending[i], nil)
		if err != nil {
			return err
		}
		tallyApplied(summary, applied)
	}

	return nil
}

func tallyApplied(summary *SyncSummary, applied Applied) {
	switch applied.Kind {
	case AppliedDeadlineCreated, AppliedDeadlineUpdated:
		summary.Deadlines++
	case AppliedCitationNotConfirmed, AppliedNeedsCase, AppliedDeadlineFailed:
		summary.Alerts++
	}
}

func logClientListed(ctx context.Context, client *models.DomicilioClient, today date.Date) error {
	id := client.ID
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &client.FirmID, Action: "domicilio.listed",
		SubjectType: models.DomicilioSubjectClient, SubjectID: &id,
		Metadata: map[string]any{"listed_through": today},
	})

	return err
}

// Windows returns <= 7-day queries from watermark-OverlapDays through today.
func Windows(listedThrough *date.Date, today date.Date) []ListQuery {
	earliest := today.AddDays(-MaxLookbackDays)
	start := earliest
	if listedThrough != nil {
		if candidate := listedThrough.AddDays(-OverlapDays); candidate.After(earliest) {
			start = candidate
		}
	}
	if start.After(today) {
		start = today
	}

	return splitSevenDayChunks(start, today)
}

func splitSevenDayChunks(start, today date.Date) []ListQuery {
	var out []ListQuery
	for from := start; !from.After(today); {
		to := from.AddDays(domicilioapi.MaxWindowDays - 1)
		if to.After(today) {
			to = today
		}
		out = append(out, ListQuery{From: from, To: to})
		from = to.AddDays(1)
	}

	return out
}

// AuthFor builds an APIAuth from stored credentials and representative CPF.
func AuthFor(client *models.DomicilioClient, cred *models.DomicilioCredential, rep *models.DomicilioRepresentative) APIAuth {
	sec := cred.Secret.Value

	return APIAuth{
		ClientID: sec.ClientID, ClientSecret: sec.ClientSecret,
		OnBehalfOf: rep.CPF.Value, TenantID: cred.TenantID, CNPJ: client.CNPJ,
	}
}

func storeListed(ctx context.Context, client *models.DomicilioClient, item ListedCommunication) (bool, error) {
	court, sentOn, awareOn, err := resolveItemDates(ctx, item)
	if err != nil {
		return false, err
	}
	index, caseID, err := matchCaseByProcess(ctx, client.FirmID, item.Process)
	if err != nil {
		return false, err
	}
	existing, err := findCommunicationBySource(ctx, client.FirmID, client.ID, item.SourceID)
	if err != nil {
		return false, err
	}
	if existing != nil {
		return false, refreshExistingComm(ctx, existing, item, caseID, awareOn)
	}

	return true, createListedComm(ctx, client, item, court, sentOn, awareOn, index, caseID)
}

func resolveItemDates(ctx context.Context, item ListedCommunication) (courtref.Ref, date.Date, *date.Date, error) {
	var court courtref.Ref
	if parsed, err := cnj.Parse(item.Process); err == nil {
		court, _ = courtref.Parse(parsed.String())
	}
	zoneName, err := models.TimeZoneFor(ctx, court)
	if err != nil {
		return courtref.Ref{}, date.Date{}, nil, err
	}
	sentOn := item.Sent.DateIn(zoneName)
	var awareOn *date.Date
	if item.Aware != nil {
		d := item.Aware.DateIn(zoneName)
		awareOn = &d
	}

	return court, sentOn, awareOn, nil
}

func matchCaseByProcess(ctx context.Context, firmID int64, process string) (*string, *int64, error) {
	num, err := cnj.Parse(process)
	if err != nil {
		return nil, nil, nil
	}
	idx, err := sealed.IndexOf(ctx, sealed.LabelCNJ, firmID, num.String())
	if err != nil {
		return nil, nil, err
	}
	lc, err := legalcase.FindByCNJ(ctx, firmID, num.String())
	if err != nil {
		return nil, nil, err
	}
	var caseID *int64
	if lc != nil {
		caseID = &lc.ID
	}

	return &idx, caseID, nil
}

func findCommunicationBySource(ctx context.Context, firmID, clientID int64, sourceID string) (*models.DomicilioCommunication, error) {
	found, err := model.Query[models.DomicilioCommunication]().WhereEq("firm_id", firmID).
		WhereEq("domicilio_client_id", clientID).WhereEq("source_id", sourceID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	return &found, err
}

func refreshExistingComm(ctx context.Context, comm *models.DomicilioCommunication, item ListedCommunication, caseID *int64, awareOn *date.Date) error {
	linkedID := comm.LegalCaseID
	if linkedID == nil {
		linkedID = caseID
	}
	outcome := nextOutcomeOnRefresh(comm.Outcome, item.Status, awareOn)

	return model.Update(ctx, comm, db.Values{
		"legal_case_id": linkedID, "outcome": outcome, "portal_status": item.Status,
		"portal_ciencia_on": awareOn, "portal_tacit": item.Tacit,
		"ciencia_due_on": item.CienciaDueOn, "last_seen_at": date.Now(ctx),
	})
}

func nextOutcomeOnRefresh(current, status string, awareOn *date.Date) string {
	awareNow := (status == models.DomicilioStatusAware || status == models.DomicilioStatusContentObtained) && awareOn != nil
	if current == models.DomicilioOutcomeCitationNotConfirmed && awareNow {
		return models.DomicilioOutcomePending
	}

	return current
}

func createListedComm(ctx context.Context, client *models.DomicilioClient, item ListedCommunication, court courtref.Ref, sentOn date.Date, awareOn *date.Date, index *string, caseID *int64) error {
	row := models.DomicilioCommunication{
		FirmID: client.FirmID, DomicilioClientID: client.ID, LegalCaseID: caseID,
		SourceID: item.SourceID, SourceProcess: crypt.NewEncrypted(item.Process), CaseNumberIndex: index,
		CourtRef: courtCodePtr(court), CourtName: item.CourtName, CourtUnit: item.CourtUnit,
		CommunicationType: item.CommunicationType, IntimationKind: item.IntimationKind, Personal: item.Personal,
		SealedAtSource: item.SealedAtSource, TermLength: item.TermLength, TermUnit: item.TermUnit,
		SentOn: sentOn, CienciaDueOn: item.CienciaDueOn, PortalStatus: item.Status,
		PortalCienciaOn: awareOn, PortalTacit: item.Tacit, Outcome: models.DomicilioOutcomePending,
		LastSeenAt: date.Now(ctx),
	}

	return model.Create(ctx, &row)
}

func courtCodePtr(court courtref.Ref) *string {
	s, ok := court.Code()
	if !ok {
		return nil
	}

	return &s
}

func truncateRunes(s string, max int) string {
	r := []rune(s)
	if len(r) <= max {
		return s
	}

	return string(r[:max])
}

func errMessagePT(err error) string {
	var apiErr *APIError
	if errors.As(err, &apiErr) {
		return apiErr.MessagePT()
	}

	return "Não foi possível conectar ao Domicílio Judicial Eletrônico."
}
