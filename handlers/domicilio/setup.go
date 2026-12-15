package domicilio

import (
	"context"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/domicilio"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// ChecklistForm binds J1 checklist updates.
type ChecklistForm struct {
	Item      string     `json:"item"`
	On        *date.Date `json:"on"`
	Reference *string    `json:"reference"`
	SignedBy  *string    `json:"signed_by"`
}

// Authorize enforces manage permission first.
func (ChecklistForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDomicilios())
}

// Rules validates checklist fields.
func (f *ChecklistForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Item, rule.Required, rule.In("representation", "authorization", "dpa").Message("Item inválido.")),
		rule.Field(&f.Reference, rule.Max(500).Message("Use no máximo 500 caracteres.")),
		rule.Field(&f.SignedBy, rule.Max(255).Message("Use no máximo 255 caracteres.")),
	)
}

// MonitoringForm binds monitoring toggle input.
type MonitoringForm struct {
	Enabled bool `json:"enabled"`
}

// Authorize enforces manage permission first.
func (MonitoringForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDomicilios())
}

// DispatchPutAction routes PUT /erp/juridico/domicilio/{id}/{action} without
// colliding with PUT /erp/juridico/domicilio/comunicacoes/{id} in Go ServeMux.
func DispatchPutAction(r *web.Request) *web.Response {
	switch r.PathValue("action") {
	case "checklist":
		return UpdateChecklist(r)
	case "credenciais":
		return StoreCredential(r)
	case "monitoramento":
		return UpdateMonitoring(r)
	default:
		return web.Fail(auth.DenyAsNotFound())
	}
}

// UpdateChecklist updates one of the three J1 items.
func UpdateChecklist(r *web.Request) *web.Response {
	client, err := requireManageClient(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[ChecklistForm]()
	if err != nil {
		return web.Fail(err)
	}
	msg, err := saveChecklistItem(r, client, in)
	if err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", msg)
}

func saveChecklistItem(r *web.Request, client *models.DomicilioClient, in ChecklistForm) (string, error) {
	ref, signedBy, err := validateChecklistDates(r, in)
	if err != nil {
		return "", err
	}
	userID := models.CurrentUser(r).ID

	return db.TransactionValue(r, func(ctx context.Context) (string, error) {
		locked, err := lockClientForUpdate(ctx, client.FirmID, client.ID)
		if err != nil {
			return "", err
		}

		return applyChecklistValues(ctx, &locked, userID, in, ref, signedBy)
	})
}

func applyChecklistValues(ctx context.Context, locked *models.DomicilioClient, userID int64, in ChecklistForm, ref, signedBy *string) (string, error) {
	if err := model.Update(ctx, locked, checklistDBValues(userID, in, ref, signedBy)); err != nil {
		return "", err
	}
	msg, err := disableMonitoringIfIncomplete(ctx, locked)
	if err != nil {
		return "", err
	}
	err = logAdmin(ctx, locked, userID, "checklist_updated", map[string]any{
		"item": in.Item, "recorded": in.On != nil, "complete": locked.ChecklistComplete(),
	})

	return msg, err
}

func disableMonitoringIfIncomplete(ctx context.Context, locked *models.DomicilioClient) (string, error) {
	if locked.MonitoringEnabled && !locked.ChecklistComplete() {
		now := date.Now(ctx)
		if err := model.Update(ctx, locked, db.Values{"monitoring_enabled": false, "monitoring_changed_at": &now}); err != nil {
			return "", err
		}

		return "Checklist atualizado. O monitoramento foi desligado: a autorização não está mais completa.", nil
	}

	return "Checklist atualizado.", nil
}

func validateChecklistDates(ctx context.Context, in ChecklistForm) (*string, *string, error) {
	ref, signedBy := trimOpt(in.Reference), trimOpt(in.SignedBy)
	if in.On == nil {
		return nil, nil, nil
	}
	if in.On.After(date.Of(date.Now(ctx).In(zone.Location))) {
		return nil, nil, refuse("on", "A data não pode estar no futuro.")
	}
	if ref == nil {
		return nil, nil, refuse("reference", "Informe a referência do documento.")
	}
	if in.Item == "authorization" && signedBy == nil {
		return nil, nil, refuse("signed_by", "Informe quem assinou a autorização ou procuração.")
	}

	return ref, signedBy, nil
}

func checklistDBValues(userID int64, in ChecklistForm, ref, signedBy *string) db.Values {
	var recBy *int64
	if in.On != nil {
		recBy = &userID
	}
	switch in.Item {
	case "representation":
		return db.Values{"representation_confirmed_on": in.On, "representation_reference": ref, "representation_recorded_by_id": recBy}
	case "authorization":
		return db.Values{"authorization_signed_on": in.On, "authorization_signed_by": signedBy, "authorization_reference": ref, "authorization_recorded_by_id": recBy}
	default:
		return db.Values{"dpa_signed_on": in.On, "dpa_reference": ref, "dpa_recorded_by_id": recBy}
	}
}

func trimOpt(v *string) *string {
	if v == nil {
		return nil
	}
	t := strings.TrimSpace(*v)
	if t == "" {
		return nil
	}

	return &t
}

// UpdateMonitoring enables or disables listing sync for the client.
func UpdateMonitoring(r *web.Request) *web.Response {
	client, err := requireManageClient(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[MonitoringForm]()
	if err == nil {
		err = applyMonitoring(r, client, in.Enabled)
	}
	if err != nil {
		return web.Fail(err)
	}
	if in.Enabled {
		return web.Back().With("status", "Monitoramento ligado.")
	}

	return web.Back().With("status", "Monitoramento desligado.")
}

func applyMonitoring(r *web.Request, client *models.DomicilioClient, enabled bool) error {
	userID := models.CurrentUser(r).ID

	return db.Transaction(r, func(ctx context.Context) error {
		locked, err := lockClientForUpdate(ctx, client.FirmID, client.ID)
		if err != nil {
			return err
		}

		return toggleMonitoringInTx(ctx, &locked, userID, enabled)
	})
}

func toggleMonitoringInTx(ctx context.Context, locked *models.DomicilioClient, userID int64, enabled bool) error {
	if enabled {
		if err := validateCanEnableMonitoring(ctx, locked); err != nil {
			return err
		}
	}
	if locked.MonitoringEnabled == enabled {
		return nil
	}
	now := date.Now(ctx)
	if err := model.Update(ctx, locked, db.Values{"monitoring_enabled": enabled, "monitoring_changed_at": &now}); err != nil {
		return err
	}

	return logAdmin(ctx, locked, userID, "monitoring_changed", map[string]any{"enabled": enabled})
}

func validateCanEnableMonitoring(ctx context.Context, client *models.DomicilioClient) error {
	if !client.ChecklistComplete() {
		return refuse("enabled", "Complete a autorização (os três itens do checklist) antes de ligar o monitoramento.")
	}
	cred, err := models.CredentialForClient(ctx, client.FirmID, client.ID)
	if err != nil {
		return err
	}
	if cred == nil {
		return refuse("enabled", "Cadastre as credenciais da API antes de ligar o monitoramento.")
	}
	rep, err := svc.RepresentativeForListing(ctx, client)
	if err == nil && rep == nil {
		return refuse("enabled", "Cadastre ao menos um representante ativo.")
	}

	return err
}
