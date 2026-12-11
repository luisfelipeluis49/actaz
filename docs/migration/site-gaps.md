# SITE port (issue #258): gaps, seams and deviations

Wave 1, module SITE: the public site and intake, the site theme and the identity admin. Rust oracle: tag `rust-final`.

## Tests

44 SITE rows of `contract/test-map.md`, 44 ported (the `Go target` column names each one).

- 4 domain tests of `services/site_theme.rs` -> `support/sitetheme/sitetheme_test.go`.
- 2 SEO domain tests of `handlers/site.rs` -> `http/pages/seo_test.go`.
- 38 HTTP tests of `tests/site*.rs` -> `tests/feature/site_*_test.go`.
- `logo_upload_enforces_csrf_...` is split in two Go tests to stay under the 20-line limit: `TestLogoUploadRejectsCrossSiteSvgAndBadImagesStripsMetadataAndIsolatesByHost` (the map target) and `TestThemeIsolatedPerHostAndResetDeletesTheLogo` (its second half).

### Skip list (ported, skipped only at the blocked step)

Everything SITE owns runs before the skip: the Gate, validation, honeypot, the exact payload handed to the capture seam, the system prompt and the history handed to the provider seam, and the audit row.

| Go test | Skips at | Blocked by |
| --- | --- | --- |
| `TestContactFormHandsOverThePrecontractBasisAndSeparateConsent` | `contacts` (`legal_basis lgpd_7_v`), `contact_consents` text hash, no newsletter row | CRM `contact_intake` / `channel_capture` (#276 owns the pipeline) |
| `TestBookingFormHandsOverAreaDateAndTime` | `contacts` row, sealed subject, `channel_capture_entries.potential_duplicate` | CRM |
| `TestChatbotLeadIsHandedOverWithAcknowledgmentAndChatbotChannel` | `contacts` row (`phone` null, `lead`) | CRM |
| `TestChatbotAnswersFromSiteContentAndLogsTheExchange` | Gemini request shape (`/v1beta/interactions`, `x-goog-api-key`, `store=false`, `thinking_level=low`) | AGENTS (Gemini transport) |
| `TestChatbotFallsBackToTheNextModel` | whole test (model-a 503, then model-b) | AGENTS (`Provider.Complete` does the fallback) |

To close them: the CRM wave sets `services.Services.SiteCapturer` (`support/siteintake`, interface `Capturer`) and the AGENTS wave sets `services.Services.SiteAssistant` (`support/siteassistant`, interface `Provider`), both in `services.New`; then replace `RecordCaptures` / `RegisterAssistant` in these tests (they set the same fields on the test app's own container, so the tests run in parallel) with the real pipeline and assert the stored rows. Until then the default capturer is `siteintake.Unavailable`: a real submission answers 503 `O atendimento on-line está indisponível no momento.` and the assistant answers 503 "not configured". `TestIntakeWithoutACapturePipelineIsUnavailableBehindTheGate` covers that path.

## Cutover checklist (read before enabling SITE in production)

- **SITE intake must not go live before CRM capture registers.** Until `services.New` sets a real `SiteCapturer`, `/contato`, `/agendamento` and `/chatbot/leads` answer 503 to every visitor: a published site would show forms that cannot be submitted. Keep the firm's identity unpublished (the Gate then answers 403 and the forms stay closed) or hold the cutover until the CRM wave lands.
- The AGENTS provider is optional: without `SiteAssistant` the chatbot answers 503 "not configured".
- Remove the legacy firm rule: `support/sitesettings.IsLegacyInstitutionalFirm` (Rust: the hard-coded `gammaro-goncalves` privacy/settings rule) compares with `config.DefaultFirmSlug`. Replace it by a firm setting and delete it once that firm saves its own revocation e-mail.
- `support/practiceareas.Opportunity` is a temporary type; alias it to `models.PracticeArea` when CRM (#273/#276) lands.

The intake checks that sit in front of the pipeline (consent text version `2026-12-04.v1`, subject area incl. `outro`) are SITE code (`support/siteintake`), with a drift guard against `resources/consent/2026-12-04.v1.json`.

## Not ported here (other modules)

- `/adm/erp-ai`, `/adm/erp-ai-auto-run`, `/adm/ai-limits`, `/adm/microsoft-connector`, `/adm/whatsapp`: they edit keys of the same identity document but belong to AGENTS, connectors and WhatsApp. All 25 keys of `PublicSiteIdentity` are modelled, and a save copies them from the locked row, so none is lost. The identity page still sends the full `identity` prop.
- Client portal login: no SITE test comes from `client_portal.rs`; the portal routes are untouched.

## Contract deviations

- `APP_URL` is read from the framework `App.URL`; tests set `APP_URL=http://localhost:8000`.
- Canonical URL assertions use the `seo.canonicalUrl` prop, not the `\/`-escaped text of the Rust HTML.
- Upload routes keep the default CSRF check (Rust exempted them and used `secure_upload_csrf`); a cross-site upload is a 403 with `X-CSRF-Error: token-mismatch`.
- Uploads use the framework's temp files; the route limits are 3 MiB (logo) and 1 MiB (favicon), the handler enforces 2 MiB (logo) and 512 KiB (favicon).
- `TrustHosts{"*"}` (`bootstrap/middleware.go`): the framework default answers 400 for any host that is not `APP_URL` or a subdomain in production, which would take down every firm's own domain. An unknown host is a 404 from tenancy.
- The default-firm fallback is `Settings.Site.DefaultFirmFallback`, read from `APP_ENV` apart from the framework's `App.Env`, so the production rule is testable.
- `go.mod`: `golang.org/x/image v0.49.0` (WebP decoding), which raises `x/sys v0.51.0` and `x/text v0.45.0`; `github.com/google/uuid` is now a direct dependency.

## laravel-go gaps and workarounds

- `r.RouteField` is the model-binding column, not the value: use `r.PathValue("slug")`.
- No `deny_unknown_fields`: `support/strictform` reads the body keys and refuses an undeclared one (422).
- The S3 variant of the `public_site_assets` disk is configured (`PUBLIC_SITE_ASSETS_STORAGE_DRIVER=s3`) but untested.

## Known failure outside SITE

`TestRotationPassesTheImmutabilityTriggersOfGuardedTables` fails on `main` (it inserts a profile named `Administrator`, which the baseline seed already holds); PR #274 fixes it.
