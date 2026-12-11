// Package siteidentity is the administrators' page for the firm's public
// identification and the website assistant opt-in (issue #63, ADR 0059).
package siteidentity

import (
	"database/sql"
	"errors"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/sitetheme"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// SettingsPath is where every change returns to.
const SettingsPath = "/adm/site-identity"

// Show renders Erp/Adm/SiteIdentity for the current firm. The page carries
// the whole identity and is never cached or kept readable in history.
func Show(r *web.Request) *web.Response {
	firm := tenancy.CurrentFirm(r)
	if firm == nil {
		return web.Abort(403)
	}

	if err := auth.Authorize(r, policies.ManageSiteIdentity(firm.ID)); err != nil {
		return web.Fail(err)
	}

	page, err := adminPage(r, firm)
	if err != nil {
		return web.Fail(err)
	}

	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func adminPage(r *web.Request, firm *models.Firm) (pages.SiteIdentityAdmin, error) {
	theme, err := adminTheme(r, firm)
	if err != nil {
		return pages.SiteIdentityAdmin{}, err
	}

	used, err := tokensUsed(r, firm.ID)

	return pages.SiteIdentityAdmin{
		FirmName: firm.Name, FirmID: firm.ID, Identity: props(firm.SiteIdentity(), used), Theme: theme,
		ThemePresets: sitetheme.PalettePresets, FontPairPresets: sitetheme.FontPairPresets,
	}, err
}

func adminTheme(r *web.Request, firm *models.Firm) (sitetheme.Resolved, error) {
	row, err := model.Query[models.FirmSiteTheme]().WhereEq("firm_id", firm.ID).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return sitetheme.Default(), nil
	}

	if err != nil {
		return sitetheme.Resolved{}, err
	}

	return sitetheme.FromModel(&row, false, firm.ID), nil
}

// orDefault is the stored text, or fallback when nothing was saved.
func orDefault(stored *string, fallback string) string {
	if stored == nil {
		return fallback
	}

	return *stored
}

func props(identity models.PublicSiteIdentity, used int64) pages.SiteIdentityProps {
	destination := orDefault(identity.TransferDestinationCountries, models.DefaultWebsiteTransferDestination)
	tier := orDefault(identity.AIMaxTier, "reasoning")

	return pages.SiteIdentityProps{
		ResponsibleName: identity.ResponsibleName, Registrations: identity.Registrations,
		RevocationEmail: identity.RevocationEmail, RevocationPhone: identity.RevocationPhone,
		WebsiteAssistantEnabled: identity.WebsiteAssistantEnabled, TransferBasisConfirmedOn: identity.TransferBasisConfirmedOn,
		TransferMechanism: identity.TransferMechanism, TransferDestinationCountries: destination,
		TransferSettingsRevision: identity.TransferSettingsRevision, ErpAIEnabled: identity.ErpAIEnabled,
		ErpAIConfirmedOn: identity.ErpAIConfirmedOn, ErpAIAutoRunReadOnly: identity.ErpAIAutoRunReadOnly,
		ErpAIAutoRunConfirmedOn:   identity.ErpAIAutoRunConfirmedOn,
		MicrosoftConnectorEnabled: identity.MicrosoftConnectorEnabled, MicrosoftConnectorConfirmedOn: identity.MicrosoftConnectorConfirmedOn,
		MicrosoftConnectorRevision: identity.MicrosoftConnectorRevision, AIMaxTier: tier,
		AIMonthlyTokenBudget: identity.AIMonthlyTokenBudget, AIClassifierEnabled: identity.AIClassifierEnabled,
		AILimitsConfirmedOn: identity.AILimitsConfirmedOn, AIMonthlyTokensUsed: used,
	}
}

// usageSQL sums the firm's tokens of the current São Paulo month from the two
// usage tables, as FirmMonthlyUsage does.
const usageSQL = `SELECT
	(SELECT COALESCE(SUM(COALESCE(total_tokens, 0)), 0) FROM agent_messages WHERE firm_id = ? AND created_at >=
		(date_trunc('month', now() AT TIME ZONE 'America/Sao_Paulo') AT TIME ZONE 'America/Sao_Paulo'))::bigint +
	(SELECT COALESCE(SUM(total_tokens), 0) FROM ai_usage_events WHERE firm_id = ? AND created_at >=
		(date_trunc('month', now() AT TIME ZONE 'America/Sao_Paulo') AT TIME ZONE 'America/Sao_Paulo'))::bigint AS used`

func tokensUsed(r *web.Request, firmID int64) (int64, error) {
	row, err := db.SelectOne[struct{ Used int64 }](r, usageSQL, firmID, firmID)

	return row.Used, err
}
