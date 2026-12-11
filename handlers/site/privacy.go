package site

import (
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/brphone"
	"github.com/luisfelipeluis49/actaz/support/siteassistant"
	"github.com/luisfelipeluis49/actaz/support/sitesettings"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Privacy renders Site/Privacy: the data controller (the firm and its
// revocation channel), the DPO and the assistant's transfer disclosure.
func Privacy(r *web.Request) *web.Response {
	firm, err := tenancy.PublicFirm(r)
	if err != nil {
		return web.Fail(err)
	}

	base, err := build(r, firm, "Site/Privacy", "/privacidade", "Política de Privacidade")
	if err != nil {
		return web.Fail(err)
	}

	dpo, err := dataProtectionOfficer(r, firm)
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, disclosure(r, firm, base, dpo))
}

// disclosure adds what the privacy page tells about the firm to the shared props.
func disclosure(r *web.Request, firm *models.Firm, base pages.SitePage, dpo *pages.PrivacyDPO) pages.PrivacyPage {
	configured := services.From(r).Settings.Gemini.IsConfigured()

	return pages.PrivacyPage{
		SitePage: base, Controller: controller(firm), DPO: dpo,
		AssistantEnabled: siteassistant.EnabledFor(configured, firm), AssistantTransfer: assistantTransfer(firm),
	}
}

// controller names the firm and the channel where consent is revoked. A firm
// that never saved one keeps the contact the page showed before identities.
func controller(firm *models.Firm) *pages.PrivacyController {
	if firm == nil {
		return nil
	}

	identity := firm.SiteIdentity()
	result := &pages.PrivacyController{Name: firm.Name, Email: identity.RevocationEmail}

	if identity.RevocationPhone != nil {
		result.Phone = normalizedPhone(*identity.RevocationPhone)
	}

	if result.Email == nil && result.Phone == nil {
		legacyContact(firm, result)
	}

	return result
}

func legacyContact(firm *models.Firm, result *pages.PrivacyController) {
	if sitesettings.IsLegacyInstitutionalFirm(firm) {
		result.UsesInstitutionalEmail = true

		return
	}

	if firm.Phone != nil {
		result.Phone = normalizedPhone(*firm.Phone)
	}
}

func normalizedPhone(number string) *string {
	if normalized := brphone.Normalize(number); normalized != "" {
		return &normalized
	}

	return nil
}

func assistantTransfer(firm *models.Firm) *pages.AssistantTransfer {
	if firm == nil || firm.PublicSiteIdentity == nil {
		return nil
	}

	identity := firm.SiteIdentity()

	return &pages.AssistantTransfer{Mechanism: identity.TransferMechanism, DestinationCountry: identity.TransferDestinationCountries}
}

func dataProtectionOfficer(r *web.Request, firm *models.Firm) (*pages.PrivacyDPO, error) {
	if firm == nil {
		return nil, nil
	}

	record, err := model.Query[models.LgpdGovernanceRecord]().WhereEq("firm_id", firm.ID).First(r)
	if isNoRows(err) {
		return nil, nil
	}

	if err != nil {
		return nil, err
	}

	return &pages.PrivacyDPO{Name: record.DPOName, Email: record.DPOEmail, Phone: record.DPOPhone}, nil
}
