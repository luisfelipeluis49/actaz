package feature_test

import (
	"bytes"
	"encoding/binary"
	"hash/crc32"
	"image"
	"image/color"
	"image/png"
	"net/http"
	"net/url"
	"os"
	"strconv"
	"strings"
	"testing"

	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/storage"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/sitetheme"
	"github.com/luisfelipeluis49/actaz/tests"
)

func withAssetsDisk() laraveltest.Option { return laraveltest.FakeDisk(sitetheme.DiskName) }

func validPNG(t *testing.T, width, height int) []byte {
	t.Helper()

	canvas := image.NewNRGBA(image.Rect(0, 0, width, height))
	for x := range width {
		for y := range height {
			canvas.Set(x, y, color.NRGBA{30, 46, 69, 255})
		}
	}

	var out bytes.Buffer
	if err := png.Encode(&out, canvas); err != nil {
		t.Fatal(err)
	}

	return out.Bytes()
}

// pngWithMetadata inserts a tEXt chunk before IEND: embedded metadata that
// the upload must strip.
func pngWithMetadata(t *testing.T, width, height int, secret string) []byte {
	t.Helper()

	base := validPNG(t, width, height)
	iend := len(base) - 12
	payload := append([]byte("GPSInfo\x00"), secret...)

	chunk := binary.BigEndian.AppendUint32(nil, uint32(len(payload)))
	chunk = append(chunk, "tEXt"...)
	chunk = append(chunk, payload...)
	chunk = binary.BigEndian.AppendUint32(chunk, crc32.ChecksumIEEE(append([]byte("tEXt"), payload...)))

	return append(append(append([]byte{}, base[:iend]...), chunk...), base[iend:]...)
}

func themeRow(t *testing.T, firm *tests.Firm) (models.FirmSiteTheme, error) {
	t.Helper()

	return model.Query[models.FirmSiteTheme]().WhereEq("firm_id", firm.Model.ID).First(firm.Client.Context())
}

func themePath(firm *tests.Firm, suffix string) string {
	return identityPathOf(firm) + "/theme" + suffix
}

func logoFile(content []byte, name string) webtest.File {
	return webtest.File{Field: "logo", Name: name, Content: content}
}

func TestDefaultThemeSnapshotIsUnchangedAndAdminPageHasSecurityHeaders(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)

	firm.Client.Get("/").AssertOK().AssertInertia("Site/Home").
		AssertProp("siteTheme.palette_key", "default").
		AssertProp("siteTheme.font_pair_key", "dm_serif_dm_sans").
		AssertInertiaMatches(assertDefaultColors)

	assertAdminPageIsPrivate(t, firm.Admin().Client().Get(identitySettings))
}

func assertAdminPageIsPrivate(t *testing.T, page *webtest.Response) {
	t.Helper()

	page.AssertOK().AssertInertia("Erp/Adm/SiteIdentity").
		AssertHeader("Cache-Control", "private, no-store").
		AssertInertiaMatches(func(props *webtest.JSON) {
			props.Has("theme").Has("theme_presets").Has("font_pair_presets")
		})

	if !strings.Contains(page.Body, `"encryptHistory":true`) {
		t.Fatal("the admin page must encrypt the browser history")
	}
}

// assertDefaultColors pins the Figma tokens of the default theme.
func assertDefaultColors(props *webtest.JSON) {
	props.Scope("siteTheme.colors", func(colors *webtest.JSON) {
		colors.Equals("primary", "#1e2e45").Equals("primary_deep", "#172435").Equals("accent", "#9a9162").
			Equals("accent_on_primary", "#9e9566").Equals("surface", "#e8e9e1").Equals("text", "#3a3a38").
			Equals("text_strong", "#1a1a1a").Equals("field", "#022a3a").Equals("muted", "#777777")
	})
}

func TestNonAdminCannotManageThemeAndCrossFirmReturns404(t *testing.T) {
	t.Parallel()

	firm, other := tests.TwoFirms(t, withAssetsDisk())

	assertThemeWritesAre(t, firm, firm.Lawyer().Client(), http.StatusForbidden)
	assertThemeWritesAre(t, firm, other.Admin().Client(), http.StatusNotFound)
	other.Admin().Client().Get(themePath(firm, "/logo")).AssertStatus(http.StatusNotFound)

	if _, err := themeRow(t, other); err == nil {
		t.Fatal("a cross-firm request must not create the other firm's theme row")
	}
}

// assertThemeWritesAre sends every write of firm's theme as client and expects status.
func assertThemeWritesAre(t *testing.T, firm *tests.Firm, client *laraveltest.Client, status int) {
	t.Helper()

	palette := map[string]any{"palette_key": "forest_ochre", "font_pair_key": "instrument", "theme_revision": 0}
	client.PutJSON(themePath(firm, ""), palette).AssertStatus(status)
	client.PostJSON(themePath(firm, "/reset"), map[string]any{"theme_revision": 0}).AssertStatus(status)
	client.Upload(themePath(firm, "/logo"), url.Values{"theme_revision": {"0"}}, logoFile(validPNG(t, 64, 64), "logo.png")).
		AssertStatus(status)
}

func customForm(primary, accent, surface, text string) url.Values {
	return url.Values{
		"palette_key": {"custom"}, "font_pair_key": {"dm_serif_dm_sans"}, "primary_color": {primary},
		"accent_color": {accent}, "surface_color": {surface}, "text_color": {text}, "theme_revision": {"0"},
	}
}

func presetForm(palette, font string) url.Values {
	return url.Values{"palette_key": {palette}, "font_pair_key": {font}, "theme_revision": {"0"}}
}

type rejectedTheme struct {
	field string
	form  url.Values
}

// rejectedThemes are the themes a save must refuse, with the field to blame.
func rejectedThemes() []rejectedTheme {
	return []rejectedTheme{
		{"palette_key", presetForm("nonexistent", "dm_serif_dm_sans")},
		{"font_pair_key", presetForm("forest_ochre", "comic_sans")},
		{"primary_color", customForm("#1e2e45; background: url(evil)", "#7a6830", "#ffffff", "#1a1a1a")},
		{"text_color", customForm("#1e2e45", "#7a6830", "#ffffff", "#cccccc")},
		{"primary_color", customForm("#f0f0f0", "#7a6830", "#ffffff", "#1a1a1a")},
		{"accent_color", customForm("#1e2e45", "#eeeeee", "#ffffff", "#1a1a1a")},
		{"accent_color", customForm("#1e2e45", "#3a3a38", "#ffffff", "#1a1a1a")},
	}
}

func TestThemeValidationRejectsBadContrastInvalidHexKeysAndStaleRevision(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	member := firm.Admin()
	admin := member.Client().From(identitySettings)

	for _, c := range rejectedThemes() {
		admin.Put(themePath(firm, ""), c.form).AssertRedirectBackWithErrors(c.field)
	}

	admin.Put(themePath(firm, ""), presetForm("forest_ochre", "playfair_source_sans")).AssertRedirectBackWithoutErrors()
	assertRevisionOneBy(t, firm, member.User.ID)

	admin.Put(themePath(firm, ""), presetForm("charcoal_sage", "instrument")).AssertRedirectBackWithErrors("theme_revision")
}

// assertRevisionOneBy: a valid save moves the revision to 1 and records who and when.
func assertRevisionOneBy(t *testing.T, firm *tests.Firm, user int64) {
	t.Helper()

	saved, err := themeRow(t, firm)
	if err != nil || saved.Revision != 1 || saved.UpdatedBy == nil || *saved.UpdatedBy != user || saved.UpdatedOn == nil {
		t.Fatalf("saved = %+v (%v)", saved, err)
	}
}

// rejectedLogos are the uploads a logo must refuse, by file name.
func rejectedLogos(t *testing.T) map[string][]byte {
	t.Helper()

	return map[string][]byte{
		"logo.svg":  []byte(`<svg xmlns="http://www.w3.org/2000/svg"></svg>`),
		"fake.png":  append([]byte("\x89PNG\r\n\x1a\n"), "not-a-real-png-body"...),
		"tiny.png":  validPNG(t, 8, 8),
		"huge.png":  make([]byte, 2*1024*1024+10),
		"empty.png": nil,
	}
}

func TestLogoUploadRejectsCrossSiteSvgAndBadImagesStripsMetadataAndIsolatesByHost(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t, withAssetsDisk())
	host := tests.Unique("tema") + ".example.test"
	firm.WithDomain(host)
	admin, upload, revision := firm.Admin().Client().From(identitySettings), themePath(firm, "/logo"), url.Values{"theme_revision": {"0"}}

	admin.WithHeader("Sec-Fetch-Site", "cross-site").Upload(upload, revision, logoFile(validPNG(t, 64, 64), "logo.png")).
		AssertStatus(http.StatusForbidden).AssertHeader("X-CSRF-Error", "token-mismatch")

	for name, content := range rejectedLogos(t) {
		admin.Upload(upload, revision, logoFile(content, name)).AssertRedirectBackWithErrors("logo")
	}

	admin.Upload(upload, revision, logoFile(secretLogo(t), "original-secret-name.png")).AssertRedirectBackWithoutErrors()
	assertLogoIsStrippedAndHostScoped(t, firm, host)
}

// secretLogo is a valid logo carrying GPS metadata that must not be stored.
func secretLogo(t *testing.T) []byte {
	t.Helper()

	withMetadata := pngWithMetadata(t, 64, 64, "SecretGPSLat-23.5505")
	if !bytes.Contains(withMetadata, []byte("SecretGPSLat")) {
		t.Fatal("the fixture must carry the metadata")
	}

	return withMetadata
}

func assertLogoIsStrippedAndHostScoped(t *testing.T, firm *tests.Firm, host string) {
	t.Helper()

	stored, err := themeRow(t, firm)
	if err != nil || stored.LogoPath == nil || strings.Contains(*stored.LogoPath, "original-secret-name") {
		t.Fatalf("stored = %+v (%v)", stored, err)
	}

	content, err := storage.Use(sitetheme.DiskName).Get(firm.Client.Context(), *stored.LogoPath)
	if err != nil || strings.Contains(string(content), "SecretGPS") {
		t.Fatalf("the stored logo kept its metadata (%v)", err)
	}

	assertAssetCaching(firm, "http://"+host+"/site-assets/logo?v=", stored.Revision)
	firm.Client.Get("/site-assets/logo").AssertStatus(http.StatusNotFound)
}

// assertAssetCaching: the asset is immutable only for the stored revision.
func assertAssetCaching(firm *tests.Firm, asset string, revision int64) {
	firm.Client.Get(asset+strconv.FormatInt(revision, 10)).AssertOK().
		AssertHeader("Content-Type", "image/png").AssertHeader("Vary", "Host").
		AssertHeaderPresent("Cache-Control")
	firm.Client.Get(asset+strconv.FormatInt(revision+99, 10)).AssertOK().
		AssertHeader("Cache-Control", "public, max-age=3600")
}

func TestThemeIsolatedPerHostAndResetDeletesTheLogo(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t, withAssetsDisk())
	host := tests.Unique("tema") + ".example.test"
	firm.WithDomain(host)
	admin := firm.Admin().Client().From(identitySettings)
	admin.Upload(themePath(firm, "/logo"), url.Values{"theme_revision": {"0"}}, logoFile(validPNG(t, 64, 64), "a.png")).
		AssertRedirectBackWithoutErrors()

	form := presetForm("forest_ochre", "cormorant_inter")
	form.Set("theme_revision", currentRevision(t, firm))
	admin.Put(themePath(firm, ""), form).AssertRedirectBackWithoutErrors()
	assertThemedSiteIsolated(t, firm, host)

	admin.Post(themePath(firm, "/reset"), url.Values{"theme_revision": {currentRevision(t, firm)}}).
		AssertRedirectBackWithoutErrors()
	firm.Client.Get("http://" + host + "/site-assets/logo").AssertStatus(http.StatusNotFound)
}

func currentRevision(t *testing.T, firm *tests.Firm) string {
	t.Helper()

	row, err := themeRow(t, firm)
	if err != nil {
		t.Fatal(err)
	}

	return strconv.FormatInt(row.Revision, 10)
}

// assertThemedSiteIsolated: the firm's host shows its theme (props and page
// head), and any other host keeps the default.
func assertThemedSiteIsolated(t *testing.T, firm *tests.Firm, host string) {
	t.Helper()

	site := firm.Client.Get("http://" + host + "/")
	site.AssertOK().AssertInertia("Site/Home").
		AssertProp("siteTheme.palette_key", "forest_ochre").
		AssertProp("siteTheme.colors.primary", "#1a332a").
		AssertProp("siteTheme.font_pair_key", "cormorant_inter")

	if !strings.Contains(site.Body, "#1a332a") || !strings.Contains(site.Body, "Cormorant Garamond") {
		t.Fatal("the themed page must carry its colors and font")
	}

	other := firm.Client.Get("/")
	other.AssertProp("siteTheme.palette_key", "default").AssertProp("siteTheme.colors.primary", "#1e2e45")

	if strings.Contains(other.Body, "#1a332a") {
		t.Fatal("another host must not see this firm's theme")
	}
}

// Drift guard: resources/js/lib/error-message.js (used by the Error page)
// matches a 403 on this exact framework message to show the session-expired
// text. Update both together.
func TestCSRFTokenMismatchMessageMatchesTheFrontendErrorPage(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	response := firm.Admin().Client().WithHeader("Sec-Fetch-Site", "cross-site").
		PostJSON(themePath(firm, "/reset"), map[string]any{"theme_revision": 0})
	response.AssertStatus(http.StatusForbidden)

	if !strings.Contains(response.Body, "CSRF token mismatch.") {
		t.Fatalf("the framework's 403 message drifted: %s", response.Body)
	}

	frontend, err := os.ReadFile("../../resources/js/lib/error-message.js")
	if err != nil || !strings.Contains(string(frontend), "CSRF_MISMATCH_MESSAGE = 'CSRF token mismatch.'") {
		t.Fatalf("the frontend no longer matches the CSRF message the framework sends (%v)", err)
	}
}
