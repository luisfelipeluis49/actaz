package calendar

import (
	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/courtcalendar"
)

// Revoke revokes a firm entry with a new revision. Global reference data is
// read-only (403); other firms' entries are 404; an entry that is not active
// cannot be revoked (404).
func Revoke(r *web.Request) *web.Response {
	entry, err := revocable(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[ReasonInput]()
	if err != nil {
		return web.Fail(err)
	}
	reason, err := requiredReason(in.Reason, "reason")
	if err == nil {
		_, err = courtcalendar.Revoke(r, entry, models.CurrentUser(r).ID, reason)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Entrada revogada. Prazos afetados aguardam revisão em Prazos.")
}

func revocable(r *web.Request) (models.CalendarEntry, error) {
	entry, err := visibleEntry(r)
	if err == nil {
		err = auth.Authorize(r, policies.UpdateEntry(&entry))
	}
	if err == nil && entry.Status != models.EntryActive {
		err = auth.DenyAsNotFound()
	}

	return entry, err
}
