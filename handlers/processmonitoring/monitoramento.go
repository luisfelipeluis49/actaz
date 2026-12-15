// Package processmonitoring implements HTTP handlers for Jurídico > Monitoramento
// and case dossier court movements (#70, ADR 0073).
package processmonitoring

import (
	"fmt"
	"net/http"
	"strconv"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/inertia"
	"go.laravel.com/validation"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services"
	svc "github.com/luisfelipeluis49/actaz/services/processmonitoring"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const (
	indexPath    = "/erp/juridico/monitoramento"
	sectionLimit = 100
)

// EnableForm binds monitor creation input.
type EnableForm struct {
	LegalCaseID string `json:"legal_case_id"`
}

// Authorize checks ManageProcessMonitoring before validation.
func (EnableForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageProcessMonitoring())
}

// Rules validates EnableForm.
func (f *EnableForm) Rules() validation.Rules { return validation.For(f) }

// RevisionForm binds optimistic-locking revision input.
type RevisionForm struct {
	Revision string `json:"revision"`
}

// Authorize checks ManageProcessMonitoring before validation.
func (RevisionForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageProcessMonitoring())
}

// Rules validates RevisionForm.
func (f *RevisionForm) Rules() validation.Rules { return validation.For(f) }

// MovementRevisionForm binds movement action revision input (case policy checked in handler).
type MovementRevisionForm struct {
	Revision string `json:"revision"`
}

// Authorize permits authenticated members; handler enforces FindVisible + UpdateCase.
func (MovementRevisionForm) Authorize(*web.Request) error { return nil }

// Rules validates MovementRevisionForm.
func (f *MovementRevisionForm) Rules() validation.Rules { return validation.For(f) }

// Index renders Erp/Law/Monitoramento/Index.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageProcessMonitoring()); err != nil {
		return web.Fail(err)
	}
	page, err := buildIndexPage(r)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func buildIndexPage(r *web.Request) (pages.MonitoramentoIndex, error) {
	userID, firmID := models.CurrentUser(r).ID, tenancy.FirmID(r)
	monitors, err := svc.MonitorsVisibleTo(r, userID, firmID)
	if err != nil {
		return pages.MonitoramentoIndex{}, err
	}
	rows, err := buildMonitorRows(r, userID, firmID, monitors)
	if err != nil {
		return pages.MonitoramentoIndex{}, err
	}
	candidates, err := svc.CandidateCases(r, userID, firmID)
	if err != nil {
		return pages.MonitoramentoIndex{}, err
	}

	return pages.MonitoramentoIndex{
		Firm: *tenancy.CurrentFirm(r), Monitors: rows, Candidates: candidates,
		Configured: services.From(r).ProcessDataSource != nil,
	}, nil
}

func buildMonitorRows(r *web.Request, userID, firmID int64, monitors []pages.MonitorView) ([]pages.MonitorRow, error) {
	ids := make([]int64, len(monitors))
	for i, m := range monitors {
		ids[i] = m.LegalCaseID
	}
	labels, err := svc.CaseTitles(r, userID, firmID, ids)
	if err != nil {
		return nil, err
	}
	rows := make([]pages.MonitorRow, 0, len(monitors))
	for _, m := range monitors {
		rows = append(rows, pages.MonitorRow{MonitorView: m, CaseLabel: labels[m.LegalCaseID]})
	}

	return rows, nil
}

// Enable turns on monitoring for a visible judicial non-sealed case.
func Enable(r *web.Request) *web.Response {
	form, err := r.Validate[EnableForm]()
	if err != nil {
		return web.Fail(err)
	}
	if err := enableMonitor(r, form.LegalCaseID); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Monitoramento ligado. A primeira verificação acontece no próximo ciclo diário.")
}

func enableMonitor(r *web.Request, rawCaseID string) error {
	caseID, err := strconv.ParseInt(strings.TrimSpace(rawCaseID), 10, 64)
	if err != nil {
		return httperr.Field("legal_case_id", "Selecione um processo.")
	}
	lc, err := legalcase.FindVisible(r, caseID)
	if err != nil {
		return err
	}
	if err := auth.Authorize(r, policies.ViewCase(lc)); err != nil {
		return err
	}
	source := services.From(r).ProcessDataSource
	if source == nil {
		return &web.Error{Status: http.StatusUnprocessableEntity, Message: "Monitoramento não configurado. Peça à administração para configurar o provedor."}
	}
	_, err = svc.Enable(r, tenancy.FirmID(r), models.CurrentUser(r).ID, lc, source.Key())

	return err
}

// Disable turns off an active monitor after checking visibility and revision.
func Disable(r *web.Request) *web.Response {
	form, err := r.Validate[RevisionForm]()
	if err != nil {
		return web.Fail(err)
	}
	if err := disableMonitor(r, form.Revision); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Monitoramento desligado.")
}

func disableMonitor(r *web.Request, rawRevision string) error {
	monitorID, err := r.PathInt("id")
	if err != nil {
		return err
	}
	firmID := tenancy.FirmID(r)
	caseID, err := svc.MonitorCaseID(r, firmID, monitorID)
	if err != nil {
		return err
	}
	if _, err := legalcase.FindVisible(r, caseID); err != nil {
		return err
	}
	rev, err := parseRevision(rawRevision)
	if err != nil {
		return err
	}

	return svc.Deactivate(r, firmID, models.CurrentUser(r).ID, monitorID, rev)
}

// Read marks a movement as lida.
func Read(r *web.Request) *web.Response {
	return handleAction(r, svc.HandlingRead, "Andamento marcado como lido.")
}

// Triage marks a movement as triada.
func Triage(r *web.Request) *web.Response {
	return handleAction(r, svc.HandlingTriage, "Andamento triado. Se houver prazo, registre-o na tela de prazos: nada é criado automaticamente.")
}

func handleAction(r *web.Request, handling svc.Handling, message string) *web.Response {
	caseID, err := r.PathInt("case_id")
	if err != nil {
		return web.Fail(err)
	}
	lc, err := legalcase.FindVisible(r, caseID)
	if err != nil {
		return web.Fail(err)
	}
	if err := auth.Authorize(r, policies.UpdateCase(lc)); err != nil {
		return web.Fail(err)
	}
	if err := applyMovementHandling(r, lc, handling); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(fmt.Sprintf("/erp/juridico/cases/%d", caseID)).With("status", message)
}

func applyMovementHandling(r *web.Request, lc *models.LegalCase, handling svc.Handling) error {
	id, err := r.PathInt("id")
	if err != nil {
		return err
	}
	form, err := r.Validate[MovementRevisionForm]()
	if err != nil {
		return err
	}
	rev, err := parseRevision(form.Revision)
	if err != nil {
		return err
	}

	return svc.HandleMovement(r, tenancy.FirmID(r), lc.ID, models.CurrentUser(r).ID, id, rev, handling)
}

// DossierSection builds the `process_monitoring` prop for a visible case dossier.
func DossierSection(r *web.Request, lc *models.LegalCase) (pages.ProcessMonitoringSection, error) {
	monitor, movements, err := svc.CaseSection(r, lc.FirmID, lc.ID, sectionLimit)
	if err != nil {
		return pages.ProcessMonitoringSection{}, err
	}

	return pages.ProcessMonitoringSection{
		Configured: services.From(r).ProcessDataSource != nil,
		Monitor:    monitor,
		Movements:  movements,
		CanHandle:  auth.Authorize(r, policies.UpdateCase(lc)) == nil,
		CanManage:  auth.Authorize(r, policies.ManageProcessMonitoring()) == nil,
	}, nil
}

func parseRevision(value string) (int64, error) {
	rev, err := strconv.ParseInt(strings.TrimSpace(value), 10, 64)
	if err != nil {
		return 0, &web.Error{Status: http.StatusConflict, Message: "Recarregue a página e tente novamente."}
	}

	return rev, nil
}
