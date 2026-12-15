package pages

import "github.com/luisfelipeluis49/actaz/models"

// MonitorView is one monitored case row for Monitoramento/Index and CaseMovements.
type MonitorView struct {
	ID                  int64   `json:"id"`
	LegalCaseID         int64   `json:"legal_case_id"`
	Tribunal            string  `json:"tribunal"`
	Provider            string  `json:"provider"`
	Active              bool    `json:"active"`
	LastCheckedAt       *string `json:"last_checked_at"`
	LastError           *string `json:"last_error"`
	ConsecutiveFailures int32   `json:"consecutive_failures"`
	Revision            int64   `json:"revision"`
	NewCount            int64   `json:"new_count"`
}

// MonitorRow is MonitorView with its case label for Monitoramento/Index.
type MonitorRow struct {
	MonitorView
	CaseLabel string `json:"case_label"`
}

// CaseOption is a candidate case in the Monitoramento/Index enable selector.
type CaseOption struct {
	ID    int64  `json:"id"`
	Label string `json:"label"`
}

// MovementView is one court movement shown on the case dossier.
type MovementView struct {
	ID          int64   `json:"id"`
	OccurredAt  string  `json:"occurred_at"`
	Code        *string `json:"code"`
	Description string  `json:"description"`
	Status      string  `json:"status"`
	Revision    int64   `json:"revision"`
}

// ProcessMonitoringSection is the `process_monitoring` prop on Erp/Law/Cases/Show.
type ProcessMonitoringSection struct {
	Configured bool           `json:"configured"`
	Monitor    *MonitorView   `json:"monitor"`
	Movements  []MovementView `json:"movements"`
	CanHandle  bool           `json:"can_handle"`
	CanManage  bool           `json:"can_manage"`
}

// MonitoramentoIndex is the Inertia page props for Erp/Law/Monitoramento/Index.
type MonitoramentoIndex struct {
	Firm       models.Firm  `json:"firm"`
	Monitors   []MonitorRow `json:"monitors"`
	Candidates []CaseOption `json:"candidates"`
	Configured bool         `json:"configured"`
}

// Component is the page file under resources/js/pages.
func (MonitoramentoIndex) Component() string { return "Erp/Law/Monitoramento/Index" }
