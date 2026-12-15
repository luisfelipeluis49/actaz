package portal

import (
	"net/http"
	"strings"

	fw "go.laravel.com/config"
	"go.laravel.com/inertia"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/portal"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// RequestLoginInput validates POST /portal/entrar.
type RequestLoginInput struct {
	Email string `json:"email"`
}

// Authorize allows any visitor on the public portal login page.
func (RequestLoginInput) Authorize(*web.Request) error { return nil }

// Rules validates the email address.
func (i *RequestLoginInput) Rules() validation.Rules {
	return validation.For(i, rule.Field(&i.Email,
		rule.Required.Message("Informe seu e-mail."),
		rule.Email.Message("Informe um e-mail válido."),
		rule.Max(255),
	))
}

// VerifyOtpInput validates POST /portal/codigo.
type VerifyOtpInput struct {
	Email string `json:"email"`
	Code  string `json:"code"`
}

// Authorize allows any visitor on the public portal OTP page.
func (VerifyOtpInput) Authorize(*web.Request) error { return nil }

// Rules validates email and OTP code.
func (i *VerifyOtpInput) Rules() validation.Rules {
	return validation.For(i,
		rule.Field(&i.Email, rule.Required.Message("Informe seu e-mail."), rule.Email.Message("Informe um e-mail válido."), rule.Max(255)),
		rule.Field(&i.Code, rule.Required.Message("Informe o código de acesso."), rule.Max(12)),
	)
}

// ShowLogin handles GET /portal/entrar.
func ShowLogin(r *web.Request) *web.Response {
	firm, err := requirePublicFirm(r)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)
	return withPortalHeaders(pages.Render(r, pages.PortalLogin{Firm: pages.PortalFirmViewFrom(firm)}))
}

// RequestLogin handles POST /portal/entrar.
func RequestLogin(r *web.Request) *web.Response {
	firm, err := requirePublicFirm(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[RequestLoginInput]()
	if err != nil {
		return web.Fail(err)
	}
	ip, ua := reqMeta(r)
	mailer := services.From(r).PortalMailer
	if err := portal.RequestLogin(r, firm, in.Email, requestOrigin(r), ip, ua, mailer); err != nil {
		return web.Fail(err)
	}
	return withPortalHeaders(web.Redirect("/portal/codigo").With("status",
		"Se o e-mail estiver habilitado para o portal neste escritório, enviaremos um link e um código de acesso."))
}

// ShowCode handles GET /portal/codigo.
func ShowCode(r *web.Request) *web.Response {
	firm, err := requirePublicFirm(r)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)
	return withPortalHeaders(pages.Render(r, pages.PortalCode{Firm: pages.PortalFirmViewFrom(firm)}))
}

// VerifyCode handles POST /portal/codigo.
func VerifyCode(r *web.Request) *web.Response {
	firm, err := requirePublicFirm(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[VerifyOtpInput]()
	if err != nil {
		return web.Fail(err)
	}
	ip, ua := reqMeta(r)
	contact, raw, err := portal.VerifyOTPCode(r, firm, in.Email, in.Code, ip, ua)
	if err != nil {
		return web.Fail(err)
	}
	if contact == nil {
		return web.Fail(httperr.Field("code", "Código inválido ou expirado."))
	}
	return completeBrowserLogin(r, raw)
}

// VerifyMagic handles GET /portal/magic.
func VerifyMagic(r *web.Request) *web.Response {
	firm, err := requirePublicFirm(r)
	if err != nil {
		return web.Fail(err)
	}
	ip, ua := reqMeta(r)
	contact, raw, err := portal.VerifyMagicToken(r, firm, r.URL.Query().Get("token"), ip, ua)
	if err != nil {
		return web.Fail(err)
	}
	if contact == nil {
		return withPortalHeaders(web.Redirect("/portal/entrar").With("status",
			"Link de acesso inválido ou expirado. Solicite um novo acesso."))
	}
	return completeBrowserLogin(r, raw)
}

// Privacy handles GET /portal/privacidade.
func Privacy(r *web.Request) *web.Response {
	firm, err := requirePublicFirm(r)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)
	return withPortalHeaders(pages.Render(r, pages.PortalPrivacy{
		Firm: pages.PortalFirmViewFrom(firm), PrivacyVersion: portal.PrivacyNoticeVersion,
	}))
}

// Logout handles POST /portal/sair.
func Logout(r *web.Request) *web.Response {
	ip, ua := reqMeta(r)
	if err := portal.LogoutSession(r, *currentClient(r), ip, ua); err != nil {
		return web.Fail(err)
	}
	inertia.ClearHistory(r)
	return withPortalHeaders(web.Redirect("/portal/entrar").WithCookie(clearSessionCookie(r)).With("status", "Sessão encerrada."))
}

// LogoutEverywhere handles POST /portal/sair-de-todos.
func LogoutEverywhere(r *web.Request) *web.Response {
	ip, ua := reqMeta(r)
	if err := portal.LogoutEverywhere(r, *currentClient(r), ip, ua); err != nil {
		return web.Fail(err)
	}
	inertia.ClearHistory(r)
	return withPortalHeaders(web.Redirect("/portal/entrar").WithCookie(clearSessionCookie(r)).
		With("status", "Todas as sessões do portal foram encerradas."))
}

func completeBrowserLogin(r *web.Request, rawSession string) *web.Response {
	if r.HasSession() {
		r.Session().Regenerate()
	}
	return withPortalHeaders(web.Redirect("/portal").WithCookie(sessionCookie(r, rawSession)))
}

func requirePublicFirm(r *web.Request) (models.Firm, error) {
	firm, err := tenancy.PublicFirm(r)
	if err != nil {
		return models.Firm{}, err
	}
	if firm == nil {
		return models.Firm{}, httperr.NotFound()
	}
	return *firm, nil
}

func reqMeta(r *web.Request) (*string, *string) {
	ip := r.IP()
	ua := r.Header.Get("User-Agent")
	var uaPtr *string
	if ua != "" {
		uaPtr = &ua
	}
	return &ip, uaPtr
}

func requestOrigin(r *web.Request) string {
	appURL := fw.From(r).App.URL
	scheme := "http"
	if r.TLS != nil || strings.HasPrefix(appURL, "https://") {
		scheme = "https"
	}
	if r.Host == "" {
		return strings.TrimRight(appURL, "/")
	}
	return scheme + "://" + r.Host
}

func sessionCookie(r *web.Request, raw string) *http.Cookie {
	return &http.Cookie{
		Name: portal.CookieName, Value: raw, Path: "/portal", HttpOnly: true,
		SameSite: http.SameSiteLaxMode, Secure: isSecureCookie(r), MaxAge: int(portal.SessionMax.Seconds()),
	}
}

func clearSessionCookie(r *web.Request) *http.Cookie {
	return &http.Cookie{
		Name: portal.CookieName, Value: "", Path: "/portal", HttpOnly: true,
		SameSite: http.SameSiteLaxMode, Secure: isSecureCookie(r), MaxAge: -1,
	}
}

func isSecureCookie(r *web.Request) bool {
	return r.TLS != nil || strings.HasPrefix(fw.From(r).App.URL, "https://")
}
