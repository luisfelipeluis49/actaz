package models

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/support/brdocuments"
)

// Domicílio Judicial Eletrônico permissions (#82).
const (
	PermissionDomicilioView   = "law.domicilio.view"
	PermissionDomicilioManage = "law.domicilio.manage"
	PermissionDomicilioOpen   = "law.domicilio.open"
)

// Legal natures and communication types.
const (
	DomicilioNaturePrivate = "private"
	DomicilioNaturePublic  = "public"

	DomicilioTypeCitation     = "citation"
	DomicilioTypeIntimation   = "intimation"
	DomicilioTypeNotification = "notification"
	DomicilioTypeVista        = "vista"
	DomicilioTypeIPTA         = "ipta"
)

// Evaluation outcomes and critical alerts.
const (
	DomicilioOutcomePending              = "pending"
	DomicilioOutcomeDeadline             = "deadline_created"
	DomicilioOutcomeCitationNotConfirmed = "citation_not_confirmed"
	DomicilioOutcomeCancelled            = "cancelled"
	DomicilioOutcomeDeadlineFailed       = "deadline_failed"

	DomicilioAlertCitationNotConfirmed = "citation_not_confirmed"
	DomicilioAlertNeedsCase            = "needs_case"
	DomicilioAlertDeadlineFailed       = "deadline_failed"
)

// Portal statuses (ComunicacaoProcessualViewModel.status).
const (
	DomicilioStatusInProgress      = "EM_CURSO"
	DomicilioStatusContentObtained = "INTEIRO_TEOR_OBTIDO"
	DomicilioStatusAware           = "CIENTE"
	DomicilioStatusAutomatic       = "CIENCIA_AUTOMATICA"
	DomicilioStatusCancelled       = "CANCELADA"

	DomicilioOpeningOpened        = "opened"
	DomicilioOpeningAlreadyOpened = "already_opened"
	DomicilioOpeningFailed        = "failed"

	DomicilioSubjectClient        = "DomicilioClient"
	DomicilioSubjectCommunication = "DomicilioCommunication"
)

// DomicilioClient is a client company followed in the Domicílio (#82).
type DomicilioClient struct {
	ID                        int64      `json:"id"`
	FirmID                    int64      `json:"firm_id"`
	ContactID                 int64      `json:"contact_id"`
	CNPJ                      string     `json:"cnpj"`
	LegalName                 string     `json:"legal_name"`
	LegalNature               string     `json:"legal_nature" db:",default"`
	RepresentationConfirmedOn *date.Date `json:"representation_confirmed_on"`
	RepresentationReference   *string    `json:"representation_reference"`
	RepresentationRecordedBy  *int64     `json:"representation_recorded_by_id" db:"representation_recorded_by_id"`
	AuthorizationSignedOn     *date.Date `json:"authorization_signed_on"`
	AuthorizationSignedBy     *string    `json:"authorization_signed_by"`
	AuthorizationReference    *string    `json:"authorization_reference"`
	AuthorizationRecordedBy   *int64     `json:"authorization_recorded_by_id" db:"authorization_recorded_by_id"`
	DPASignedOn               *date.Date `json:"dpa_signed_on" db:"dpa_signed_on"`
	DPAReference              *string    `json:"dpa_reference" db:"dpa_reference"`
	DPARecordedBy             *int64     `json:"dpa_recorded_by_id" db:"dpa_recorded_by_id"`
	MonitoringEnabled         bool       `json:"monitoring_enabled" db:",default"`
	MonitoringChangedAt       *time.Time `json:"monitoring_changed_at"`
	ListedThrough             *date.Date `json:"listed_through"`
	LastListedAt              *time.Time `json:"last_listed_at"`
	LastListError             *string    `json:"last_list_error"`
	ContractEndedOn           *date.Date `json:"contract_ended_on"`
	CreatedByID               *int64     `json:"created_by_id"`
	CreatedAt                 time.Time  `json:"created_at"`
	UpdatedAt                 time.Time  `json:"updated_at"`
}

// TableName returns the database table.
func (DomicilioClient) TableName() string { return "domicilio_clients" }

// IsPublicLaw reports whether the company is a public-law entity.
func (c *DomicilioClient) IsPublicLaw() bool { return c.LegalNature == DomicilioNaturePublic }

// ChecklistComplete reports whether the J1 3-item checklist is filled and the
// contract is still active.
func (c *DomicilioClient) ChecklistComplete() bool {
	return c.RepresentationConfirmedOn != nil && c.AuthorizationSignedOn != nil &&
		nonBlank(c.AuthorizationSignedBy) && nonBlank(c.AuthorizationReference) &&
		c.DPASignedOn != nil && c.ContractEndedOn == nil
}

// FormattedCNPJ returns the CNPJ formatted with punctuation.
func (c *DomicilioClient) FormattedCNPJ() string { return brdocuments.FormatCNPJ(c.CNPJ) }

// DisplayName returns "Razão Social / CNPJ XX.XXX.XXX/XXXX-XX".
func (c *DomicilioClient) DisplayName() string {
	return c.LegalName + " / CNPJ " + c.FormattedCNPJ()
}

func nonBlank(v *string) bool { return v != nil && len(trim(v)) > 0 }

func trim(v *string) string {
	s := *v
	for len(s) > 0 && (s[0] == ' ' || s[0] == '\t' || s[0] == '\n') {
		s = s[1:]
	}
	for len(s) > 0 && (s[len(s)-1] == ' ' || s[len(s)-1] == '\t' || s[len(s)-1] == '\n') {
		s = s[:len(s)-1]
	}

	return s
}

// FindDomicilioClientForFirm loads a client company owned by firmID, else 404.
func FindDomicilioClientForFirm(ctx context.Context, firmID, id int64) (*DomicilioClient, error) {
	found, err := model.Query[DomicilioClient]().WhereEq("id", id).WhereEq("firm_id", firmID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, auth.DenyAsNotFound()
	}

	return &found, err
}

// DomicilioRepresentative links a firm member with encrypted CPF to a client.
type DomicilioRepresentative struct {
	ID                int64                   `json:"id"`
	FirmID            int64                   `json:"firm_id"`
	DomicilioClientID int64                   `json:"domicilio_client_id"`
	UserID            int64                   `json:"user_id"`
	CPF               crypt.Encrypted[string] `json:"-" db:"cpf"`
	CPFHint           string                  `json:"cpf_hint" db:"cpf_hint"`
	CreatedByID       *int64                  `json:"created_by_id"`
	CreatedAt         time.Time               `json:"created_at"`
	UpdatedAt         time.Time               `json:"updated_at"`
}

// TableName returns the database table.
func (DomicilioRepresentative) TableName() string { return "domicilio_representatives" }

// RepresentativeForUser loads the representative row for userID on clientID in firmID.
func RepresentativeForUser(ctx context.Context, firmID, clientID, userID int64) (*DomicilioRepresentative, error) {
	found, err := model.Query[DomicilioRepresentative]().WhereEq("firm_id", firmID).
		WhereEq("domicilio_client_id", clientID).WhereEq("user_id", userID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	return &found, err
}

// DomicilioSecret holds OAuth2 client_credentials, never exposed in logs/JSON.
type DomicilioSecret struct {
	ClientID     string `json:"client_id"`
	ClientSecret string `json:"client_secret"`
}

// String redacts credentials in logs/fmt output.
func (DomicilioSecret) String() string { return "DomicilioSecret([redacted])" }

// GoString redacts credentials in %#v output.
func (DomicilioSecret) GoString() string { return "DomicilioSecret([redacted])" }

// DomicilioCredential holds the encrypted API credentials of a client company.
type DomicilioCredential struct {
	ID                int64                            `json:"id"`
	FirmID            int64                            `json:"firm_id"`
	DomicilioClientID int64                            `json:"domicilio_client_id"`
	Secret            crypt.Encrypted[DomicilioSecret] `json:"-" db:"secret"`
	TenantID          *string                          `json:"tenant_id"`
	TestedAt          *time.Time                       `json:"tested_at"`
	TestOK            *bool                            `json:"test_ok"`
	SetByID           *int64                           `json:"set_by_id"`
	CreatedAt         time.Time                        `json:"created_at"`
	UpdatedAt         time.Time                        `json:"updated_at"`
}

// TableName returns the database table.
func (DomicilioCredential) TableName() string { return "domicilio_credentials" }

// CredentialForClient returns the stored credential row for clientID in firmID, or nil.
func CredentialForClient(ctx context.Context, firmID, clientID int64) (*DomicilioCredential, error) {
	found, err := model.Query[DomicilioCredential]().WhereEq("firm_id", firmID).
		WhereEq("domicilio_client_id", clientID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	return &found, err
}

// CommunicationContent holds the links returned by Abrir Teor, redacted in logs.
type CommunicationContent struct {
	Links           []string `json:"links"`
	AdditionalLinks []string `json:"additional_links"`
}

// String redacts links in logs.
func (CommunicationContent) String() string { return "CommunicationContent([redacted])" }

// DomicilioCommunication is one listed court communication for a client company.
type DomicilioCommunication struct {
	ID                 int64                                  `json:"id"`
	FirmID             int64                                  `json:"firm_id"`
	DomicilioClientID  int64                                  `json:"domicilio_client_id"`
	LegalCaseID        *int64                                 `json:"legal_case_id"`
	SourceID           string                                 `json:"source_id"`
	SourceProcess      crypt.Encrypted[string]                `json:"-" db:"source_process"`
	CaseNumberIndex    *string                                `json:"-" db:"case_number_index"`
	CourtRef           *string                                `json:"court_ref"`
	CourtName          *string                                `json:"court_name"`
	CourtUnit          *string                                `json:"court_unit"`
	CommunicationType  string                                 `json:"communication_type"`
	IntimationKind     *string                                `json:"intimation_kind"`
	Personal           *bool                                  `json:"personal"`
	SealedAtSource     bool                                   `json:"sealed_at_source" db:",default"`
	TermLength         *int32                                 `json:"term_length"`
	TermUnit           *string                                `json:"term_unit"`
	SentOn             date.Date                              `json:"sent_on"`
	CienciaDueOn       *date.Date                             `json:"ciencia_due_on"`
	PortalStatus       string                                 `json:"portal_status"`
	PortalCienciaOn    *date.Date                             `json:"portal_ciencia_on"`
	PortalTacit        bool                                   `json:"portal_tacit" db:",default"`
	OpeningClaimedAt   *time.Time                             `json:"opening_claimed_at"`
	OpenedAt           *time.Time                             `json:"opened_at"`
	OpenedByID         *int64                                 `json:"opened_by_id"`
	Content            *crypt.Encrypted[CommunicationContent] `json:"-" db:"content"`
	DJENPublicationID  *int64                                 `json:"djen_publication_id" db:"djen_publication_id"`
	Outcome            string                                 `json:"outcome" db:",default"`
	DeadlineID         *int64                                 `json:"deadline_id"`
	AlertKind          *string                                `json:"alert_kind"`
	AlertRaisedAt      *time.Time                             `json:"alert_raised_at"`
	SuggestedTaskDueOn *date.Date                             `json:"suggested_task_due_on"`
	TaskID             *int64                                 `json:"task_id"`
	LastSeenAt         time.Time                              `json:"last_seen_at"`
	CreatedAt          time.Time                              `json:"created_at"`
	UpdatedAt          time.Time                              `json:"updated_at"`
}

// TableName returns the database table.
func (DomicilioCommunication) TableName() string { return "domicilio_communications" }

// IsCitation reports whether the communication is a citation.
func (c *DomicilioCommunication) IsCitation() bool {
	return c.CommunicationType == DomicilioTypeCitation
}

// IsCancelled reports whether the court cancelled the communication.
func (c *DomicilioCommunication) IsCancelled() bool {
	return c.PortalStatus == DomicilioStatusCancelled
}

// ProcessNumber returns the decrypted source_process.
func (c *DomicilioCommunication) ProcessNumber() string { return c.SourceProcess.Value }

// OpenedContent returns the decrypted links if the communication was opened.
func (c *DomicilioCommunication) OpenedContent() *CommunicationContent {
	if c.Content == nil {
		return nil
	}
	v := c.Content.Value
	if v.Links == nil {
		v.Links = []string{}
	}
	if v.AdditionalLinks == nil {
		v.AdditionalLinks = []string{}
	}

	return &v
}

// DomicilioTypeLabel returns the pt-BR label used in J3 confirmation text.
func DomicilioTypeLabel(kind string) string {
	switch kind {
	case DomicilioTypeCitation:
		return "citação"
	case DomicilioTypeIntimation:
		return "intimação"
	case DomicilioTypeNotification:
		return "notificação"
	case DomicilioTypeVista:
		return "vista"
	default:
		return "comunicação"
	}
}

// DomicilioConfirmationText returns the exact pt-BR J3 warning message.
func DomicilioConfirmationText(client *DomicilioClient, comm *DomicilioCommunication) string {
	return fmt.Sprintf(
		"Atenção: ao abrir o conteúdo desta %s, será registrada ciência oficial no Domicílio Judicial Eletrônico em nome de %s usando seu CPF, iniciando o prazo processual. Confirma?",
		DomicilioTypeLabel(comm.CommunicationType), client.DisplayName(),
	)
}

// DomicilioOpening is the append-only audit log of Abrir Teor calls (J3).
type DomicilioOpening struct {
	ID                       int64                    `json:"id"`
	FirmID                   int64                    `json:"firm_id"`
	DomicilioClientID        int64                    `json:"domicilio_client_id"`
	DomicilioCommunicationID int64                    `json:"domicilio_communication_id"`
	UserID                   *int64                   `json:"user_id"`
	CPF                      *crypt.Encrypted[string] `json:"-" db:"cpf"`
	UserPseudonym            *string                  `json:"user_pseudonym"`
	ClientCNPJ               string                   `json:"client_cnpj"`
	SourceID                 string                   `json:"source_id"`
	CommunicationType        string                   `json:"communication_type"`
	OpenedAtUTC              time.Time                `json:"opened_at_utc"`
	CourtLocalAt             string                   `json:"court_local_at"`
	CourtTimeZone            string                   `json:"court_time_zone"`
	CourtLocalDate           date.Date                `json:"court_local_date"`
	HTTPStatus               *int32                   `json:"http_status"`
	Result                   string                   `json:"result"`
	ConfirmationText         string                   `json:"confirmation_text"`
}

// TableName returns the database table.
func (DomicilioOpening) TableName() string { return "domicilio_openings" }

// NewDomicilioOpening holds inputs to append a DomicilioOpening row.
type NewDomicilioOpening struct {
	Client           *DomicilioClient
	Communication    *DomicilioCommunication
	UserID           int64
	CPF              string
	OpenedAt         time.Time
	CourtLocalAt     string
	CourtTimeZone    string
	CourtLocalDate   date.Date
	HTTPStatus       *int32
	Result           string
	ConfirmationText string
}

// RecordDomicilioOpening writes an immutable opening entry.
func RecordDomicilioOpening(ctx context.Context, in NewDomicilioOpening) (DomicilioOpening, error) {
	encCPF := crypt.NewEncrypted(in.CPF)
	uid := in.UserID
	row := DomicilioOpening{
		FirmID: in.Client.FirmID, DomicilioClientID: in.Client.ID, DomicilioCommunicationID: in.Communication.ID,
		UserID: &uid, CPF: &encCPF, ClientCNPJ: in.Client.CNPJ, SourceID: in.Communication.SourceID,
		CommunicationType: in.Communication.CommunicationType, OpenedAtUTC: in.OpenedAt,
		CourtLocalAt: in.CourtLocalAt, CourtTimeZone: in.CourtTimeZone, CourtLocalDate: in.CourtLocalDate,
		HTTPStatus: in.HTTPStatus, Result: in.Result, ConfirmationText: in.ConfirmationText,
	}

	return row, model.Create(ctx, &row)
}
