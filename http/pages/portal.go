package pages

import (
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
)

// PortalFirmView is the minimal firm header shown on client-portal pages.
type PortalFirmView struct {
	Name            string  `json:"name"`
	OabRegistration *string `json:"oab_registration"`
	Phone           *string `json:"phone"`
	WhatsappNumber  *string `json:"whatsapp_number"`
}

// PortalFirmViewFrom builds a PortalFirmView from a Firm model.
func PortalFirmViewFrom(f models.Firm) PortalFirmView {
	return PortalFirmView{
		Name: f.Name, OabRegistration: f.OabRegistration,
		Phone: f.Phone, WhatsappNumber: f.WhatsappNumber,
	}
}

// PortalCaseSummary is one case card on the client portal index or header.
type PortalCaseSummary struct {
	ID                  int64   `json:"id"`
	Title               string  `json:"title"`
	CaseNumber          *string `json:"case_number"`
	Status              string  `json:"status"`
	StatusLabel         string  `json:"status_label"`
	Court               *string `json:"court"`
	PortalStatusSummary *string `json:"portal_status_summary"`
	OpenRequestsCount   int64   `json:"open_requests_count"`
}

// PortalMovementView is a client-approved publication summary.
type PortalMovementView struct {
	ID               int64     `json:"id"`
	AvailabilityDate date.Date `json:"availability_date"`
	Summary          string    `json:"summary"`
}

// PortalDeadlineView is a portal-visible deadline.
type PortalDeadlineView struct {
	ID            int64     `json:"id"`
	Title         string    `json:"title"`
	Kind          string    `json:"kind"`
	KindLabel     string    `json:"kind_label"`
	SoftDeadline  date.Date `json:"soft_deadline"`
	FatalDeadline date.Date `json:"fatal_deadline"`
	StatusLabel   string    `json:"status_label"`
}

// PortalDocumentRequestView is a document requested from the client in the portal.
type PortalDocumentRequestView struct {
	ID                int64      `json:"id"`
	Label             string     `json:"label"`
	ExpectedKindLabel string     `json:"expected_kind_label"`
	Instruction       *string    `json:"instruction"`
	DueOn             *date.Date `json:"due_on"`
	StatusLabel       string     `json:"status_label"`
	ClientMessage     *string    `json:"client_message"`
	CanUpload         bool       `json:"can_upload"`
}

// PortalLogin is the props of `Portal/Login`.
type PortalLogin struct {
	Firm PortalFirmView `json:"firm"`
}

// Component returns the Inertia page path.
func (PortalLogin) Component() string { return "Portal/Login" }

// PortalCode is the props of `Portal/Code`.
type PortalCode struct {
	Firm PortalFirmView `json:"firm"`
}

// Component returns the Inertia page path.
func (PortalCode) Component() string { return "Portal/Code" }

// PortalPrivacy is the props of `Portal/Privacy`.
type PortalPrivacy struct {
	Firm           PortalFirmView `json:"firm"`
	PrivacyVersion string         `json:"privacy_version"`
}

// Component returns the Inertia page path.
func (PortalPrivacy) Component() string { return "Portal/Privacy" }

// PortalIndex is the props of `Portal/Index`.
type PortalIndex struct {
	Firm        PortalFirmView      `json:"firm"`
	ContactName string              `json:"contact_name"`
	Cases       []PortalCaseSummary `json:"cases"`
}

// Component returns the Inertia page path.
func (PortalIndex) Component() string { return "Portal/Index" }

// PortalCaseShow is the props of `Portal/CaseShow`.
type PortalCaseShow struct {
	Firm             PortalFirmView              `json:"firm"`
	ContactName      string                      `json:"contact_name"`
	LegalCase        PortalCaseSummary           `json:"legal_case"`
	Movements        []PortalMovementView        `json:"movements"`
	Deadlines        []PortalDeadlineView        `json:"deadlines"`
	DocumentRequests []PortalDocumentRequestView `json:"document_requests"`
}

// Component returns the Inertia page path.
func (PortalCaseShow) Component() string { return "Portal/CaseShow" }
