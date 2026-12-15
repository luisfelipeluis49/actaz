package pages

import (
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/team"
)

// DomicilioClientRow summarizes one client company on the Domicílio index.
type DomicilioClientRow struct {
	ID                int64      `json:"id"`
	LegalName         string     `json:"legal_name"`
	CNPJ              string     `json:"cnpj"`
	LegalNature       string     `json:"legal_nature"`
	ChecklistComplete bool       `json:"checklist_complete"`
	MonitoringEnabled bool       `json:"monitoring_enabled"`
	HasCredentials    bool       `json:"has_credentials"`
	Representatives   int        `json:"representatives"`
	LastListedAt      *time.Time `json:"last_listed_at"`
	LastListError     *string    `json:"last_list_error"`
	ContractEndedOn   *date.Date `json:"contract_ended_on"`
}

// DomicilioCommunicationRow represents one communication (metadata only until opened).
type DomicilioCommunicationRow struct {
	ID                 int64      `json:"id"`
	ClientID           int64      `json:"client_id"`
	ClientName         string     `json:"client_name"`
	LegalCaseID        *int64     `json:"legal_case_id"`
	CaseTitle          *string    `json:"case_title"`
	CaseNumber         string     `json:"case_number"`
	CommunicationType  string     `json:"communication_type"`
	TypeLabel          string     `json:"type_label"`
	CourtName          *string    `json:"court_name"`
	CourtUnit          *string    `json:"court_unit"`
	SentOn             date.Date  `json:"sent_on"`
	CienciaDueOn       *date.Date `json:"ciencia_due_on"`
	PortalStatus       string     `json:"portal_status"`
	Outcome            string     `json:"outcome"`
	AlertKind          *string    `json:"alert_kind"`
	SuggestedTaskDueOn *date.Date `json:"suggested_task_due_on"`
	TaskID             *int64     `json:"task_id"`
	DeadlineID         *int64     `json:"deadline_id"`
	FatalDeadline      *date.Date `json:"fatal_deadline"`
	OpenedAt           *time.Time `json:"opened_at"`
}

// DomicilioContactOption is a client contact picker entry.
type DomicilioContactOption struct {
	ID   int64  `json:"id" db:"id"`
	Name string `json:"name" db:"name"`
}

// DomicilioIndex is the props of Erp/Law/Domicilio/Index.
type DomicilioIndex struct {
	Firm           models.Firm                 `json:"firm"`
	Clients        []DomicilioClientRow        `json:"clients"`
	Alerts         []DomicilioCommunicationRow `json:"alerts"`
	Communications []DomicilioCommunicationRow `json:"communications"`
	Contacts       []DomicilioContactOption    `json:"contacts"`
	CanManage      bool                        `json:"can_manage"`
	SyncEnabled    bool                        `json:"sync_enabled"`
}

// Component returns the Inertia page name.
func (DomicilioIndex) Component() string { return "Erp/Law/Domicilio/Index" }

// DomicilioChecklistItem represents one item of the J1 authorization checklist.
type DomicilioChecklistItem struct {
	On         *date.Date `json:"on"`
	Reference  *string    `json:"reference"`
	SignedBy   *string    `json:"signed_by"`
	RecordedBy *string    `json:"recorded_by"`
}

// DomicilioChecklist groups all three J1 items.
type DomicilioChecklist struct {
	Representation DomicilioChecklistItem `json:"representation"`
	Authorization  DomicilioChecklistItem `json:"authorization"`
	DPA            DomicilioChecklistItem `json:"dpa"`
	Complete       bool                   `json:"complete"`
}

// DomicilioRepresentativeRow represents one company representative (masked CPF).
type DomicilioRepresentativeRow struct {
	ID     int64  `json:"id"`
	UserID int64  `json:"user_id"`
	Name   string `json:"name"`
	CPF    string `json:"cpf"`
	Active bool   `json:"active"`
}

// DomicilioCredentialStatus reports credential presence/tests without ever exposing secrets.
type DomicilioCredentialStatus struct {
	Present     bool       `json:"present"`
	TenantKnown bool       `json:"tenant_known"`
	TestedAt    *time.Time `json:"tested_at"`
	TestOK      *bool      `json:"test_ok"`
	UpdatedAt   *time.Time `json:"updated_at"`
}

// DomicilioShowClient holds safe display fields of a DomicilioClient.
type DomicilioShowClient struct {
	ID                  int64      `json:"id"`
	LegalName           string     `json:"legal_name"`
	CNPJ                string     `json:"cnpj"`
	LegalNature         string     `json:"legal_nature"`
	MonitoringEnabled   bool       `json:"monitoring_enabled"`
	MonitoringChangedAt *time.Time `json:"monitoring_changed_at"`
	LastListedAt        *time.Time `json:"last_listed_at"`
	LastListError       *string    `json:"last_list_error"`
	ListedThrough       *date.Date `json:"listed_through"`
	ContractEndedOn     *date.Date `json:"contract_ended_on"`
}

// DomicilioShow is the props of Erp/Law/Domicilio/Show.
type DomicilioShow struct {
	Firm            models.Firm                  `json:"firm"`
	Client          DomicilioShowClient          `json:"client"`
	Checklist       DomicilioChecklist           `json:"checklist"`
	Representatives []DomicilioRepresentativeRow `json:"representatives"`
	Credential      DomicilioCredentialStatus    `json:"credential"`
	Members         []team.MemberOption          `json:"members"`
	Communications  []DomicilioCommunicationRow  `json:"communications"`
	CanManage       bool                         `json:"can_manage"`
}

// Component returns the Inertia page name.
func (DomicilioShow) Component() string { return "Erp/Law/Domicilio/Show" }

// DomicilioClientBrief identifies the client on the communication detail page.
type DomicilioClientBrief struct {
	ID          int64  `json:"id"`
	LegalName   string `json:"legal_name"`
	CNPJ        string `json:"cnpj"`
	LegalNature string `json:"legal_nature"`
}

// DomicilioCommunicationDetails holds metadata shown on the communication page.
type DomicilioCommunicationDetails struct {
	IntimationKind    *string    `json:"intimation_kind"`
	Personal          *bool      `json:"personal"`
	SealedAtSource    bool       `json:"sealed_at_source"`
	TermLength        *int32     `json:"term_length"`
	TermUnit          *string    `json:"term_unit"`
	PortalCienciaOn   *date.Date `json:"portal_ciencia_on"`
	DJENPublicationID *int64     `json:"djen_publication_id"`
}

// DomicilioCaseOption lists a visible case for linking.
type DomicilioCaseOption struct {
	ID    int64  `json:"id"`
	Title string `json:"title"`
}

// DomicilioPublicationOption lists a DJEN publication on the linked case.
type DomicilioPublicationOption struct {
	ID               int64     `json:"id"`
	AvailabilityDate date.Date `json:"availability_date"`
	Tribunal         string    `json:"tribunal"`
}

// DomicilioCommunication is the props of Erp/Law/Domicilio/Communication.
type DomicilioCommunication struct {
	Firm             models.Firm                   `json:"firm"`
	Communication    *DomicilioCommunicationRow    `json:"communication"`
	Client           DomicilioClientBrief          `json:"client"`
	Details          DomicilioCommunicationDetails `json:"details"`
	Content          *models.CommunicationContent  `json:"content"`
	Deadline         *models.Deadline              `json:"deadline"`
	ConfirmationText string                        `json:"confirmation_text"`
	OpenBlockers     []string                      `json:"open_blockers"`
	Cases            []DomicilioCaseOption         `json:"cases"`
	Publications     []DomicilioPublicationOption  `json:"publications"`
	CanWork          bool                          `json:"can_work"`
}

// Component returns the Inertia page name.
func (DomicilioCommunication) Component() string { return "Erp/Law/Domicilio/Communication" }
