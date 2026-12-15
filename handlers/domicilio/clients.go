package domicilio

import (
	"context"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/brdocuments"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// StoreClientForm binds client company creation input.
type StoreClientForm struct {
	ContactID   *int64 `json:"contact_id"`
	CNPJ        string `json:"cnpj"`
	LegalName   string `json:"legal_name"`
	LegalNature string `json:"legal_nature"`
}

// Authorize checks permission before validation.
func (StoreClientForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDomicilios())
}

// Rules validates client creation fields.
func (f *StoreClientForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.ContactID, rule.Required.Message("Selecione o cliente.")),
		rule.Field(&f.CNPJ, rule.Required.Message("Informe o CNPJ."), rule.Max(20).Message("CNPJ inválido.")),
		rule.Field(&f.LegalName, rule.Required.Message("Informe a razão social."), rule.Max(255).Message("Use no máximo 255 caracteres.")),
		rule.Field(&f.LegalNature, rule.Required.Message("Informe a natureza jurídica."), rule.In("private", "public").Message("Natureza jurídica inválida.")),
	)
}

// UpdateClientForm binds client update input.
type UpdateClientForm struct {
	LegalName       string     `json:"legal_name"`
	LegalNature     string     `json:"legal_nature"`
	ContractEndedOn *date.Date `json:"contract_ended_on"`
}

// Authorize checks permission before validation.
func (UpdateClientForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDomicilios())
}

// Rules validates client update fields.
func (f *UpdateClientForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.LegalName, rule.Required.Message("Informe a razão social."), rule.Max(255).Message("Use no máximo 255 caracteres.")),
		rule.Field(&f.LegalNature, rule.Required.Message("Informe a natureza jurídica."), rule.In("private", "public").Message("Natureza jurídica inválida.")),
	)
}

// Index renders Erp/Law/Domicilio/Index.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewDomicilios()); err != nil {
		return web.Fail(err)
	}
	page, err := buildIndexPage(r)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func buildIndexPage(r *web.Request) (pages.DomicilioIndex, error) {
	firmID, userID := tenancy.FirmID(r), models.CurrentUser(r).ID
	canManage := tenancy.Can(r, models.PermissionDomicilioManage)
	clients, err := buildClientRows(r, firmID)
	if err != nil {
		return pages.DomicilioIndex{}, err
	}
	comms, alerts, err := indexCommunications(r, userID, firmID, canManage)
	if err != nil {
		return pages.DomicilioIndex{}, err
	}
	contacts, err := clientContactOptions(r, firmID, canManage)

	return pages.DomicilioIndex{
		Firm: *tenancy.CurrentFirm(r), Clients: clients, Alerts: alerts, Communications: comms,
		Contacts: contacts, CanManage: canManage, SyncEnabled: services.From(r).Settings.Domicilio.SyncEnabled,
	}, err
}

func indexCommunications(ctx context.Context, userID, firmID int64, canManage bool) ([]pages.DomicilioCommunicationRow, []pages.DomicilioCommunicationRow, error) {
	comms, err := communicationRows(ctx, userID, firmID, nil, canManage)
	if err != nil {
		return nil, nil, err
	}
	alerts := []pages.DomicilioCommunicationRow{}
	for _, c := range comms {
		if c.AlertKind != nil {
			alerts = append(alerts, c)
		}
	}

	return comms, alerts, nil
}

func buildClientRows(ctx context.Context, firmID int64) ([]pages.DomicilioClientRow, error) {
	clients, err := model.Query[models.DomicilioClient]().WhereEq("firm_id", firmID).
		OrderBy("legal_name").OrderBy("id").Get(ctx)
	if err != nil {
		return nil, err
	}
	rows := make([]pages.DomicilioClientRow, 0, len(clients))
	for i := range clients {
		row, err := toClientRow(ctx, &clients[i])
		if err != nil {
			return nil, err
		}
		rows = append(rows, row)
	}

	return rows, nil
}

func toClientRow(ctx context.Context, c *models.DomicilioClient) (pages.DomicilioClientRow, error) {
	reps, err := model.Query[models.DomicilioRepresentative]().WhereEq("firm_id", c.FirmID).
		WhereEq("domicilio_client_id", c.ID).Count(ctx)
	if err != nil {
		return pages.DomicilioClientRow{}, err
	}
	cred, err := models.CredentialForClient(ctx, c.FirmID, c.ID)

	return pages.DomicilioClientRow{
		ID: c.ID, LegalName: c.LegalName, CNPJ: c.FormattedCNPJ(), LegalNature: c.LegalNature,
		ChecklistComplete: c.ChecklistComplete(), MonitoringEnabled: c.MonitoringEnabled,
		HasCredentials: cred != nil, Representatives: int(reps),
		LastListedAt: c.LastListedAt, LastListError: c.LastListError, ContractEndedOn: c.ContractEndedOn,
	}, err
}

func clientContactOptions(ctx context.Context, firmID int64, canManage bool) ([]pages.DomicilioContactOption, error) {
	if !canManage {
		return []pages.DomicilioContactOption{}, nil
	}
	rows, err := db.Select[pages.DomicilioContactOption](ctx,
		"SELECT id, name FROM contacts WHERE firm_id = ? AND contact_type = 'client' ORDER BY name", firmID)
	if rows == nil {
		rows = []pages.DomicilioContactOption{}
	}

	return rows, err
}

// Store creates a DomicilioClient for the firm.
func Store(r *web.Request) *web.Response {
	in, err := r.Validate[StoreClientForm]()
	if err != nil {
		return web.Fail(err)
	}
	client, err := createDomicilioClient(r, in)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(clientPath(client.ID)).With("status", "Empresa cadastrada. Preencha a autorização (checklist).")
}

func createDomicilioClient(r *web.Request, in StoreClientForm) (models.DomicilioClient, error) {
	firmID, userID := tenancy.FirmID(r), models.CurrentUser(r).ID
	cnpj, err := validateNewClientData(r, firmID, *in.ContactID, in.CNPJ)
	if err != nil {
		return models.DomicilioClient{}, err
	}
	row := models.DomicilioClient{
		FirmID: firmID, ContactID: *in.ContactID, CNPJ: cnpj,
		LegalName: strings.TrimSpace(in.LegalName), LegalNature: in.LegalNature, CreatedByID: &userID,
	}
	if err := model.Create(r, &row); err != nil {
		return models.DomicilioClient{}, err
	}
	err = logAdmin(r, &row, userID, "client_created", map[string]any{"legal_nature": row.LegalNature})

	return row, err
}

func validateNewClientData(ctx context.Context, firmID, contactID int64, rawCNPJ string) (string, error) {
	exists, err := model.Query[models.Contact]().WhereEq("id", contactID).WhereEq("firm_id", firmID).Exists(ctx)
	if err != nil || !exists {
		return "", contactErrOrRefuse(err)
	}
	cnpj, ok := brdocuments.ParseCNPJ(rawCNPJ)
	if !ok {
		return "", refuse("cnpj", "CNPJ inválido: confira os dígitos verificadores.")
	}
	taken, err := model.Query[models.DomicilioClient]().WhereEq("firm_id", firmID).WhereEq("cnpj", cnpj).Exists(ctx)
	if err == nil && taken {
		return "", refuse("cnpj", "Esta empresa já está cadastrada no Domicílio.")
	}

	return cnpj, err
}

func contactErrOrRefuse(err error) error {
	if err != nil {
		return err
	}

	return refuse("contact_id", "Selecione um cliente do escritório.")
}

// Show renders Erp/Law/Domicilio/Show.
func Show(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewDomicilios()); err != nil {
		return web.Fail(err)
	}
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(err)
	}
	client, err := models.FindDomicilioClientForFirm(r, tenancy.FirmID(r), id)
	if err != nil {
		return web.Fail(err)
	}
	page, err := buildShowPage(r, client)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func buildShowPage(r *web.Request, client *models.DomicilioClient) (pages.DomicilioShow, error) {
	firmID, userID, canManage := tenancy.FirmID(r), models.CurrentUser(r).ID, tenancy.Can(r, models.PermissionDomicilioManage)
	repRows, names, err := loadShowRepsAndNames(r, client)
	if err != nil {
		return pages.DomicilioShow{}, err
	}
	cred, err := loadCredentialStatus(r, firmID, client.ID)
	members, err2 := showMembers(r, firmID, canManage)
	comms, err3 := communicationRows(r, userID, firmID, &client.ID, canManage)
	page := pages.DomicilioShow{
		Firm: *tenancy.CurrentFirm(r), Client: toShowClient(client), Checklist: buildChecklist(client, names),
		Representatives: repRows, Credential: cred, Members: members, Communications: comms, CanManage: canManage,
	}

	return page, firstErr(err, err2, err3)
}

func firstErr(errs ...error) error {
	for _, err := range errs {
		if err != nil {
			return err
		}
	}

	return nil
}

func loadShowRepsAndNames(ctx context.Context, client *models.DomicilioClient) ([]pages.DomicilioRepresentativeRow, map[int64]string, error) {
	reps, err := model.Query[models.DomicilioRepresentative]().WhereEq("firm_id", client.FirmID).
		WhereEq("domicilio_client_id", client.ID).OrderBy("id").Get(ctx)
	if err != nil {
		return nil, nil, err
	}
	ids := collectShowUserIDs(client, reps)
	names, err := userNameMap(ctx, ids)
	if err != nil {
		return nil, nil, err
	}
	rows, err := buildRepresentativeRows(ctx, client.FirmID, reps, names)

	return rows, names, err
}

func buildRepresentativeRows(ctx context.Context, firmID int64, reps []models.DomicilioRepresentative, names map[int64]string) ([]pages.DomicilioRepresentativeRow, error) {
	rows := make([]pages.DomicilioRepresentativeRow, 0, len(reps))
	for _, rep := range reps {
		active, err := team.IsActiveMember(ctx, firmID, rep.UserID)
		if err != nil {
			return nil, err
		}
		rows = append(rows, pages.DomicilioRepresentativeRow{
			ID: rep.ID, UserID: rep.UserID, Name: names[rep.UserID], CPF: brdocuments.MaskCPF(rep.CPFHint), Active: active,
		})
	}

	return rows, nil
}

func collectShowUserIDs(c *models.DomicilioClient, reps []models.DomicilioRepresentative) []int64 {
	var ids []int64
	for _, r := range reps {
		ids = append(ids, r.UserID)
	}
	for _, opt := range []*int64{c.RepresentationRecordedBy, c.AuthorizationRecordedBy, c.DPARecordedBy} {
		if opt != nil {
			ids = append(ids, *opt)
		}
	}

	return ids
}

type idNameRow struct {
	ID   int64  `db:"id"`
	Name string `db:"name"`
}

func userNameMap(ctx context.Context, ids []int64) (map[int64]string, error) {
	out := map[int64]string{}
	if len(ids) == 0 {
		return out, nil
	}
	rows, err := db.Select[idNameRow](ctx, "SELECT id, name FROM users WHERE id = ANY(?)", ids)
	for _, r := range rows {
		out[r.ID] = r.Name
	}

	return out, err
}

func loadCredentialStatus(ctx context.Context, firmID, clientID int64) (pages.DomicilioCredentialStatus, error) {
	cred, err := models.CredentialForClient(ctx, firmID, clientID)
	if err != nil || cred == nil {
		return pages.DomicilioCredentialStatus{}, err
	}

	return pages.DomicilioCredentialStatus{
		Present: true, TenantKnown: cred.TenantID != nil, TestedAt: cred.TestedAt,
		TestOK: cred.TestOK, UpdatedAt: &cred.UpdatedAt,
	}, nil
}

func showMembers(ctx context.Context, firmID int64, canManage bool) ([]team.MemberOption, error) {
	if !canManage {
		return []team.MemberOption{}, nil
	}

	return team.Members(ctx, firmID)
}

func toShowClient(c *models.DomicilioClient) pages.DomicilioShowClient {
	return pages.DomicilioShowClient{
		ID: c.ID, LegalName: c.LegalName, CNPJ: c.FormattedCNPJ(), LegalNature: c.LegalNature,
		MonitoringEnabled: c.MonitoringEnabled, MonitoringChangedAt: c.MonitoringChangedAt,
		LastListedAt: c.LastListedAt, LastListError: c.LastListError, ListedThrough: c.ListedThrough,
		ContractEndedOn: c.ContractEndedOn,
	}
}

func buildChecklist(c *models.DomicilioClient, names map[int64]string) pages.DomicilioChecklist {
	nameOf := func(id *int64) *string {
		if id == nil {
			return nil
		}
		if n, ok := names[*id]; ok {
			return &n
		}

		return nil
	}

	return pages.DomicilioChecklist{
		Representation: pages.DomicilioChecklistItem{On: c.RepresentationConfirmedOn, Reference: c.RepresentationReference, RecordedBy: nameOf(c.RepresentationRecordedBy)},
		Authorization:  pages.DomicilioChecklistItem{On: c.AuthorizationSignedOn, Reference: c.AuthorizationReference, SignedBy: c.AuthorizationSignedBy, RecordedBy: nameOf(c.AuthorizationRecordedBy)},
		DPA:            pages.DomicilioChecklistItem{On: c.DPASignedOn, Reference: c.DPAReference, RecordedBy: nameOf(c.DPARecordedBy)},
		Complete:       c.ChecklistComplete(),
	}
}

// Update updates a client company and revokes credentials immediately on contract end.
func Update(r *web.Request) *web.Response {
	client, err := requireManageClient(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[UpdateClientForm]()
	if err == nil {
		err = applyClientUpdate(r, client, in)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Empresa atualizada.")
}

func applyClientUpdate(r *web.Request, client *models.DomicilioClient, in UpdateClientForm) error {
	userID := models.CurrentUser(r).ID

	return db.Transaction(r, func(ctx context.Context) error {
		locked, err := lockClientForUpdate(ctx, client.FirmID, client.ID)
		if err != nil {
			return err
		}

		return saveClientAndEndContract(ctx, &locked, userID, in)
	})
}

func saveClientAndEndContract(ctx context.Context, locked *models.DomicilioClient, userID int64, in UpdateClientForm) error {
	fields := changedClientFields(locked, in)
	ending := locked.ContractEndedOn == nil && in.ContractEndedOn != nil
	monitoring := locked.MonitoringEnabled && in.ContractEndedOn == nil
	if err := model.Update(ctx, locked, db.Values{
		"legal_name": strings.TrimSpace(in.LegalName), "legal_nature": in.LegalNature,
		"contract_ended_on": in.ContractEndedOn, "monitoring_enabled": monitoring,
	}); err != nil {
		return err
	}
	if err := logAdmin(ctx, locked, userID, "client_updated", map[string]any{"fields": fields}); err != nil || !ending {
		return err
	}
	deleted, err := hardDeleteCredentials(ctx, locked)
	if err != nil {
		return err
	}

	return logAdmin(ctx, locked, userID, "contract_ended", map[string]any{"credentials_deleted": deleted})
}

func lockClientForUpdate(ctx context.Context, firmID, id int64) (models.DomicilioClient, error) {
	return model.Query[models.DomicilioClient]().WhereEq("id", id).WhereEq("firm_id", firmID).LockForUpdate().First(ctx)
}

func changedClientFields(c *models.DomicilioClient, in UpdateClientForm) []string {
	fields := []string{}
	if c.LegalName != strings.TrimSpace(in.LegalName) {
		fields = append(fields, "legal_name")
	}
	if c.LegalNature != in.LegalNature {
		fields = append(fields, "legal_nature")
	}
	if !equalOptDates(c.ContractEndedOn, in.ContractEndedOn) {
		fields = append(fields, "contract_ended_on")
	}

	return fields
}

func equalOptDates(a, b *date.Date) bool {
	if a == nil || b == nil {
		return a == nil && b == nil
	}

	return *a == *b
}
