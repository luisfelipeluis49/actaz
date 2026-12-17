package feature_test

import (
	"net/http"
	"net/url"
	"testing"

	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func aiLimitsPath(firm *tests.Firm) string { return identityPathOf(firm) + "/ai-limits" }

func aiLimits(budget any, revision any) map[string]any {
	return map[string]any{"max_tier": "balanced", "monthly_token_budget": budget, "transfer_settings_revision": revision}
}

func TestAdminAILimitsPermissionsCrossFirmAndStaleRevision(t *testing.T) {
	t.Parallel()

	firm, other := tests.TwoFirms(t)
	firm.SetIdentity(models.PublicSiteIdentity{})
	admin := adminClient(firm)

	firm.Staff().Client().PostJSON(aiLimitsPath(firm), aiLimits(5000, 0)).AssertStatus(http.StatusForbidden)
	admin.PostJSON(aiLimitsPath(other), aiLimits(5000, 0)).AssertStatus(http.StatusNotFound)
	assertAILimitsRefused(t, firm, admin)

	body := aiLimits(5000, 0)
	body["classifier_enabled"] = true
	admin.PostJSON(aiLimitsPath(firm), body).AssertRedirect(identitySettings)
	assertAILimitsSaved(t, firm)

	admin.Get(identitySettings).AssertOK().AssertHeader("Cache-Control", "private, no-store")
}

func assertAILimitsRefused(t *testing.T, firm *tests.Firm, admin *laraveltest.Client) {
	t.Helper()

	admin.PostJSON(aiLimitsPath(firm), aiLimits(5000, 999)).AssertStatus(http.StatusUnprocessableEntity)
	admin.PostJSON(aiLimitsPath(firm), aiLimits(int64(1_000_000_000_001), 0)).AssertStatus(http.StatusUnprocessableEntity)
	admin.PostJSON(aiLimitsPath(firm), aiLimits(-1, 0)).AssertStatus(http.StatusUnprocessableEntity)

	if firm.Identity().AIMaxTier != nil {
		t.Fatal("a refused save must leave the limits untouched")
	}
}

func assertAILimitsSaved(t *testing.T, firm *tests.Firm) {
	t.Helper()

	identity := firm.Identity()
	if identity.EffectiveAIMaxTier() != "balanced" || identity.AIMonthlyTokenBudget == nil || *identity.AIMonthlyTokenBudget != 5000 ||
		!identity.AIClassifierEnabled || identity.AILimitsConfirmedBy == nil || identity.AILimitsConfirmedOn == nil ||
		identity.TransferSettingsRevision != 1 {
		t.Fatalf("identity after save: %+v", identity)
	}

	if countActivity(t, firm, "firm.ai_limits_updated") != 1 {
		t.Fatal("the save must be logged once")
	}
}

func TestAdminAILimitsAcceptsTheBrowserForm(t *testing.T) {
	t.Parallel()

	firm, _ := tests.TwoFirms(t)
	firm.SetIdentity(models.PublicSiteIdentity{})

	form := url.Values{"max_tier": {"fast"}, "monthly_token_budget": {""}, "classifier_enabled": {"true"}, "transfer_settings_revision": {"0"}}
	adminClient(firm).Post(aiLimitsPath(firm), form).AssertRedirect(identitySettings)

	identity := firm.Identity()
	if identity.AIMonthlyTokenBudget != nil || !identity.AIClassifierEnabled || identity.EffectiveAIMaxTier() != "fast" {
		t.Fatalf("identity after form save: %+v", identity)
	}
}
