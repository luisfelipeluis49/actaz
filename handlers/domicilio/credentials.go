package domicilio

import (
	"context"
	"database/sql"
	"errors"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services"
	svc "github.com/luisfelipeluis49/actaz/services/domicilio"
	"github.com/luisfelipeluis49/actaz/support/brdocuments"
	"github.com/luisfelipeluis49/actaz/support/team"
)

// RepresentativeForm binds representative creation.
type RepresentativeForm struct {
	UserID *int64 `json:"user_id"`
	CPF    string `json:"cpf"`
}

// Authorize enforces manage permission first.
func (RepresentativeForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDomicilios())
}

// Rules validates representative fields.
func (f *RepresentativeForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.UserID, rule.Required.Message("Selecione o membro da equipe.")),
		rule.Field(&f.CPF, rule.Required.Message("Informe o CPF."), rule.Max(20).Message("CPF inválido.")),
	)
}

// CredentialForm binds OAuth2 credential updates.
type CredentialForm struct {
	ClientID     string `json:"client_id"`
	ClientSecret string `json:"client_secret"`
}

// Authorize enforces manage permission first.
func (CredentialForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDomicilios())
}

// Rules validates credential fields.
func (f *CredentialForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.ClientID, rule.Required.Message("Informe o client_id gerado pela empresa."), rule.Max(255).Message("Use no máximo 255 caracteres.")),
		rule.Field(&f.ClientSecret, rule.Required.Message("Informe o client_secret gerado pela empresa."), rule.Max(1000).Message("Use no máximo 1000 caracteres.")),
	)
}

// StoreRepresentative registers an active member + encrypted CPF as representative.
func StoreRepresentative(r *web.Request) *web.Response {
	client, err := requireManageClient(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[RepresentativeForm]()
	if err == nil {
		err = saveRepresentative(r, client, in)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Representante cadastrado.")
}

func saveRepresentative(r *web.Request, client *models.DomicilioClient, in RepresentativeForm) error {
	cpf, err := validateRepresentative(r, client.ID, client.FirmID, *in.UserID, in.CPF)
	if err != nil {
		return err
	}
	userID := models.CurrentUser(r).ID
	row := models.DomicilioRepresentative{
		FirmID: client.FirmID, DomicilioClientID: client.ID, UserID: *in.UserID,
		CPF: crypt.NewEncrypted(cpf), CPFHint: cpf[len(cpf)-2:], CreatedByID: &userID,
	}
	if err := model.Create(r, &row); err != nil {
		return err
	}

	return logAdmin(r, client, userID, "representative_added", map[string]any{"representative_id": row.ID, "user_id": *in.UserID})
}

func validateRepresentative(ctx context.Context, clientID, firmID, targetUserID int64, rawCPF string) (string, error) {
	active, err := team.IsActiveMember(ctx, firmID, targetUserID)
	if err != nil {
		return "", err
	}
	if !active {
		return "", refuse("user_id", "Selecione um membro ativo do escritório.")
	}
	cpf, ok := brdocuments.ParseCPF(rawCPF)
	if !ok {
		return "", refuse("cpf", "CPF inválido: confira os dígitos verificadores.")
	}
	existing, err := models.RepresentativeForUser(ctx, firmID, clientID, targetUserID)
	if err == nil && existing != nil {
		return "", refuse("user_id", "Este membro já é representante desta empresa.")
	}

	return cpf, err
}

// DestroyRepresentative removes a company representative.
func DestroyRepresentative(r *web.Request) *web.Response {
	client, err := requireManageClient(r)
	if err != nil {
		return web.Fail(err)
	}
	repID, err := r.PathInt("representative_id")
	if err == nil {
		err = deleteRepresentative(r, client, repID)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Representante removido.")
}

func deleteRepresentative(r *web.Request, client *models.DomicilioClient, repID int64) error {
	row, err := model.Query[models.DomicilioRepresentative]().WhereEq("id", repID).
		WhereEq("domicilio_client_id", client.ID).WhereEq("firm_id", client.FirmID).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return auth.DenyAsNotFound()
	}
	if err != nil {
		return err
	}
	if _, err := db.Exec(r, "DELETE FROM domicilio_representatives WHERE id = ? AND firm_id = ?", row.ID, client.FirmID); err != nil {
		return err
	}

	return logAdmin(r, client, models.CurrentUser(r).ID, "representative_removed", map[string]any{
		"representative_id": repID, "user_id": row.UserID,
	})
}

// StoreCredential sets or rotates encrypted OAuth2 API credentials.
func StoreCredential(r *web.Request) *web.Response {
	client, err := requireManageClient(r)
	if err != nil {
		return web.Fail(err)
	}
	if client.ContractEndedOn != nil {
		return web.Fail(refuse("client_id", "O contrato desta empresa terminou."))
	}
	in, err := r.Validate[CredentialForm]()
	if err == nil {
		err = saveCredential(r, client, in)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Credenciais salvas. Elas não serão exibidas novamente.")
}

func saveCredential(r *web.Request, client *models.DomicilioClient, in CredentialForm) error {
	userID := models.CurrentUser(r).ID
	sec := models.DomicilioSecret{ClientID: strings.TrimSpace(in.ClientID), ClientSecret: strings.TrimSpace(in.ClientSecret)}

	return db.Transaction(r, func(ctx context.Context) error {
		locked, err := lockClientForUpdate(ctx, client.FirmID, client.ID)
		if err != nil {
			return err
		}
		if locked.ContractEndedOn != nil {
			return refuse("client_id", "O contrato desta empresa terminou.")
		}
		action, err := upsertCredentialRow(ctx, &locked, userID, sec)
		if err != nil {
			return err
		}

		return logAdmin(ctx, &locked, userID, action, map[string]any{})
	})
}

func upsertCredentialRow(ctx context.Context, client *models.DomicilioClient, userID int64, sec models.DomicilioSecret) (string, error) {
	existing, err := model.Query[models.DomicilioCredential]().WhereEq("firm_id", client.FirmID).
		WhereEq("domicilio_client_id", client.ID).LockForUpdate().First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		row := models.DomicilioCredential{
			FirmID: client.FirmID, DomicilioClientID: client.ID, Secret: crypt.NewEncrypted(sec), SetByID: &userID,
		}
		return "credentials_set", model.Create(ctx, &row)
	}
	if err != nil {
		return "", err
	}
	err = model.Update(ctx, &existing, db.Values{
		"secret": crypt.NewEncrypted(sec), "tenant_id": nil, "tested_at": nil, "test_ok": nil, "set_by_id": userID,
	})

	return "credentials_rotated", err
}

// DestroyCredential hard-deletes credentials and stops monitoring.
func DestroyCredential(r *web.Request) *web.Response {
	client, err := requireManageClient(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := revokeCredentialInTx(r, client); err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Credenciais revogadas e apagadas. O monitoramento foi desligado.")
}

func revokeCredentialInTx(r *web.Request, client *models.DomicilioClient) error {
	userID := models.CurrentUser(r).ID

	return db.Transaction(r, func(ctx context.Context) error {
		locked, err := lockClientForUpdate(ctx, client.FirmID, client.ID)
		if err != nil {
			return err
		}
		deleted, err := hardDeleteCredentials(ctx, &locked)
		if err != nil {
			return err
		}

		return logAdmin(ctx, &locked, userID, "credentials_revoked", map[string]any{"deleted": deleted})
	})
}

// StoreConnectionTest tests credentials via GET /api/v1/eu.
func StoreConnectionTest(r *web.Request) *web.Response {
	client, err := requireManageClient(r)
	if err != nil {
		return web.Fail(err)
	}
	msg, err := runConnectionTest(r, client)
	if err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", msg)
}

func runConnectionTest(r *web.Request, client *models.DomicilioClient) (string, error) {
	cred, rep, err := loadTestAuthInputs(r, client)
	if err != nil {
		return "", err
	}
	authInfo := svc.AuthFor(client, cred, rep)
	authInfo.TenantID = nil
	tenant, apiErr := services.From(r).DomicilioAPI.Whoami(r, &authInfo)

	return recordConnectionTest(r, client, cred, tenant, apiErr)
}

func loadTestAuthInputs(r *web.Request, client *models.DomicilioClient) (*models.DomicilioCredential, *models.DomicilioRepresentative, error) {
	cred, err := models.CredentialForClient(r, client.FirmID, client.ID)
	if err != nil {
		return nil, nil, err
	}
	if cred == nil {
		return nil, nil, refuse("connection", "Cadastre as credenciais antes de testar.")
	}
	rep, err := pickRepresentativeForTest(r, client)
	if err != nil {
		return nil, nil, err
	}
	if rep == nil {
		return nil, nil, refuse("connection", "Cadastre ao menos um representante antes de testar.")
	}

	return cred, rep, nil
}

func pickRepresentativeForTest(r *web.Request, client *models.DomicilioClient) (*models.DomicilioRepresentative, error) {
	rep, err := models.RepresentativeForUser(r, client.FirmID, client.ID, models.CurrentUser(r).ID)
	if err != nil || rep != nil {
		return rep, err
	}

	return svc.RepresentativeForListing(r, client)
}

func recordConnectionTest(r *web.Request, client *models.DomicilioClient, cred *models.DomicilioCredential, tenant string, apiErr error) (string, error) {
	ok := apiErr == nil
	nextTenant := cred.TenantID
	if ok {
		nextTenant = &tenant
	}
	affected, err := persistConnectionTest(r, client.FirmID, cred, nextTenant, ok)
	if err != nil {
		return "", err
	}
	if affected == 0 {
		return "As credenciais foram alteradas durante o teste. Execute o teste novamente.", nil
	}

	return finishConnectionTest(r, client, ok, apiErr)
}

func persistConnectionTest(r *web.Request, firmID int64, cred *models.DomicilioCredential, nextTenant *string, ok bool) (int64, error) {
	now := date.Now(r)
	res, err := db.Exec(r,
		`UPDATE domicilio_credentials SET tested_at = ?, test_ok = ?, tenant_id = ?, updated_at = ?
		 WHERE id = ? AND firm_id = ? AND updated_at = ?`,
		now, ok, nextTenant, now, cred.ID, firmID, cred.UpdatedAt,
	)
	if err != nil {
		return 0, err
	}

	return res.RowsAffected()
}

func finishConnectionTest(r *web.Request, client *models.DomicilioClient, ok bool, apiErr error) (string, error) {
	if err := logAdmin(r, client, models.CurrentUser(r).ID, "connection_tested", map[string]any{"ok": ok}); err != nil {
		return "", err
	}
	if ok {
		return "Conexão com o Domicílio funcionando.", nil
	}

	return "Falha na conexão: " + apiErrorMsgPT(apiErr), nil
}

func apiErrorMsgPT(err error) string {
	var apiErr *svc.APIError
	if errors.As(err, &apiErr) {
		return apiErr.MessagePT()
	}

	return "Não foi possível conectar ao Domicílio Judicial Eletrônico."
}
