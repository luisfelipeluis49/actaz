package shared

import (
	"strings"

	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// SiteIdentityChecklist is the shared `siteIdentity` prop.
type SiteIdentityChecklist struct {
	Missing []string `json:"missing"`
}

// siteIdentity tells the firm's administrators what the public identity still
// lacks, on the ERP and ADM pages only; everyone else gets null.
func siteIdentity(r *web.Request) any {
	member := tenancy.From(r)
	path := r.URL.Path

	inErp := path == "/erp" || strings.HasPrefix(path, "/erp/") || strings.HasPrefix(path, "/adm/")
	if member == nil || !inErp || member.Profile.Name != models.ProfileAdministrator || !member.Membership.Active {
		return nil
	}

	return SiteIdentityChecklist{Missing: member.Firm.SiteIdentity().Missing()}
}
