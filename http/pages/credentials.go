package pages

import (
	"time"

	"github.com/luisfelipeluis49/actaz/models"
)

// CredentialRow is a vault entry as the list shows it: labels only, never the
// login, the password or the notes.
type CredentialRow struct {
	ID            int64     `json:"id"`
	PortalName    string    `json:"portal_name"`
	CourtRef      *string   `json:"court_ref"`
	LegalCaseID   *int64    `json:"legal_case_id"`
	CaseTitle     *string   `json:"case_title"`
	HolderUserID  *int64    `json:"holder_user_id"`
	HolderName    *string   `json:"holder_name"`
	CreatedByName *string   `json:"created_by_name"`
	UpdatedAt     time.Time `json:"updated_at"`
}

// Choice is an id and a label for a select.
type Choice struct {
	ID    int64  `json:"id"`
	Title string `json:"title"`
}

// Credentials is the props of `Erp/Law/Credentials/Index`.
type Credentials struct {
	Firm        models.Firm     `json:"firm"`
	Credentials []CredentialRow `json:"credentials"`
	Cases       []Choice        `json:"cases"`
	Members     []Choice        `json:"members"`
	CanManage   bool            `json:"can_manage"`
}

// Component is the page file under resources/js/pages.
func (Credentials) Component() string { return "Erp/Law/Credentials/Index" }
