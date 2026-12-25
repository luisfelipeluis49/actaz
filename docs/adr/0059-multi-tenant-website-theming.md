# ADR 0059: Multi-Tenant Website Theming

- **Status:** Accepted
- **Date:** 2026-12-06
- **Issue:** [#63](https://github.com/luisfelipeluis49/actaz/issues/63)
- **Extended by:** [ADR 0091](0091-own-public-website.md): the default logo and icon are the firm's initials; only the demo firm keeps its designed logo

## Context

ActaZ serves a public institutional website (`Site/*` Inertia pages wrapped in `SiteLayout`) for each tenant law firm. Today:

1. **Host-to-firm resolution (`src/http/middleware/resolve_firm.rs`):** `resolve_public_firm` reads `request.host()`, strips any trailing dot and lowercases it, and looks up `Firm::domain`. In `local` and `testing`, unmatched hosts fall back to `ACTAZ_DEFAULT_FIRM_SLUG` (`gammaro-goncalves`); in other environments, unmatched hosts return `404`.
2. **Public identity (`src/models/firm.rs`, `PublicSiteIdentity`):** Stores firm-level public OAB registrations, revocation contact, and AI/connector toggles in `firms.public_site_identity` (JSONB). `src/http/handlers/site.rs` passes `seo` and `publicIdentity` to `Site/*` pages.
3. **Styling tokens (`resources/css/app.css`):** Tailwind CSS v4 `@theme` defines the institutional palette (`--color-navy: #1e2e45`, `--color-navy-deep: #172435`, `--color-sand: #e8e9e1`, `--color-gold: #9a9162`, `--color-gold-on-navy: #9e9566`, `--color-ink: #3a3a38`, `--color-ink-strong: #1a1a1a`, `--color-field: #022a3a`, `--color-muted: #777777`) and font stacks (`--font-display: 'DM Serif Display', ...`, `--font-body: 'DM Sans', ...`).
4. **Fonts (`resources/views/app.html`):** Previously loaded `Instrument Sans`, `Instrument Serif`, `DM Serif Display`, and `DM Sans` from `fonts.bunny.net`, which introduced external third-party network requests from the public site.

Firms need to customize their public website's logo, optional favicon, color palette, and font pair without writing custom CSS, without degrading WCAG 2.1 AA accessibility, and without breaking the current Gammaro & Gonçalves default design.

## Decision

### 1. Firm-Scoped Theme Model (`firm_site_themes`)

Store each firm's theme in a dedicated `firm_site_themes` table (`firm_id` unique FK to `firms(id)`):
- `palette_key` (allowlisted preset key, default `'default'`)
- Validated 7-character hex colors (`#rrggbb`): `primary_color`, `primary_deep_color`, `accent_color`, `accent_on_primary_color`, `surface_color`, `text_color`, `text_strong_color`, `field_color`, `muted_color`
- `font_pair_key` (allowlisted self-hosted font pair key, default `'dm_serif_dm_sans'`)
- `logo_path`, `logo_mime_type`, `logo_width`, `logo_height`
- `favicon_path`, `favicon_mime_type`
- `revision` (`BIGINT`), `updated_by` (`FK users(id)`), `updated_on` (`VARCHAR(32)`) for stale-tab optimistic concurrency and auditability.

A missing or invalid theme row falls back deterministically to the default theme (identical to the existing Figma design tokens).

### 2. Curated Palettes, Font Allowlist, and No User CSS

- **No user-supplied CSS strings:** Only validated `#rrggbb` hex values and allowlisted keys are accepted. Server-side props emit a structured `siteTheme` object (`palette`, `fonts`, `logoUrl`, `faviconUrl`, `revision`), and `SiteLayout` applies the validated CSS custom properties (`--color-navy`, `--color-navy-deep`, `--color-sand`, `--color-gold`, `--color-gold-on-navy`, `--color-ink`, `--color-ink-strong`, `--color-field`, `--color-muted`, `--font-display`, `--font-body`) via React inline `style` on the root wrapper (and `<meta name="theme-color">`), ensuring SSR output includes the exact theme on first paint with no flash of default theme.
- **Self-hosted fonts:** Remove the external `fonts.bunny.net` link from `resources/views/app.html`. Bundle curated `@fontsource/*` WOFF2 font packages (`DM Serif Display` + `DM Sans`, `Instrument Serif` + `Instrument Sans`, `Playfair Display` + `Source Sans 3`, `Cormorant Garamond` + `Inter`) via Vite with `font-display: swap`, so the public site makes zero external network requests.
- **Shared theme helper:** Expose `crate::services::site_theme::resolve_for_firm` (and frontend `siteThemeVars` helper) so the website assistant widget and future client portal (#62) can reuse the exact same tokens.

### 3. Deterministic Contrast & Hex Validation (Rust)

- Every submitted color must be a valid `#rrggbb` hex string.
- For any non-default palette, Rust computes WCAG 2.1 relative luminance and contrast ratios:
  - `text_color` on `surface_color` >= `4.5:1`
  - `#ffffff` on `primary_color` >= `4.5:1`
  - `accent_color` on `surface_color` >= `3.0:1`
  - `text_strong_color` on `accent_color` >= `4.5:1`
- The admin preview computes the same ratios live in pt-BR, and the server refuses to persist a failing theme (`422` validation errors in pt-BR).
- Resetting to default (`palette_key = 'default'`) restores the exact original Figma design tokens (`#1e2e45`, `#9a9162`, `#e8e9e1`, `#3a3a38`, etc.).

### 4. Public Asset Storage & Secure Upload Pipeline

- **Separate disk (`public_site_assets`):** Configured in `src/config/filesystems.rs` at `storage/app/public/site-assets` by default, or on S3 via `PUBLIC_SITE_ASSETS_STORAGE_DRIVER=s3` with `PUBLIC_SITE_ASSETS_S3_BUCKET`, or a Laravel Cloud bucket named `public_site_assets`; the bucket is private and the app streams the files. Completely separate from the encrypted `vault` disk because logos and favicons are public assets.
- **Secure upload:** Logo and favicon uploads use `secure_upload_csrf` + `LimitUploads` + `SecureMultipartRequest` (bounded in-memory body, no plaintext temp files).
- **Magic-byte sniffing & sanitization:** Only PNG, JPEG, and WebP are accepted by magic bytes; SVG is explicitly rejected. Images are decoded with `image` (`png`, `jpeg`, `webp`), checked for minimum/maximum dimensions (16×16 to 2048×2048 for logos; 16×16 to 512×512 for favicons), and re-encoded to PNG, which strips all EXIF, GPS, XMP, and text metadata. Original filenames are never persisted; objects are stored under `firms/{firm_id}/{kind}-{uuid}.png`.
- **Host-only public serving:** `/site-assets/logo` and `/site-assets/favicon` resolve the firm solely from the request `Host` header via `resolve_public_firm` (never from query/path firm IDs), include `Vary: Host`, `X-Content-Type-Options: nosniff`, and immutable cache headers when versioned by `?v={revision}`. Authenticated admin previews use `/adm/site-identity/{firm_id}/theme/logo` and `/adm/site-identity/{firm_id}/theme/favicon` with cross-firm `404` and `cache-control: private, no-store`.

## Consequences

- Zero external font CDN requests from the public site or ERP.
- Default Gammaro & Gonçalves site appearance and CSS tokens remain 100% unchanged.
- Tenant isolation is enforced on both admin mutations (firm context + `404` on cross-firm `firm_id`) and public asset reads (host-only resolution).
